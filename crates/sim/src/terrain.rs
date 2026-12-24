use crate::biomes::{Biome, biome_passable};
use crate::constants::{START_REGION_MIN, WORLD_SIZE};
use crate::content::ResourceType;
use crate::map::{KEEP_FOOTPRINT, Tile};
use crate::math::{Fx, V2, spline};
use crate::noise::fbm;
use crate::plates::{PlateSample, Plates};
use crate::presets::{MapBias, map_preset_by_index};
use crate::rng::{Rng, hash2, mix_seed};

/// Deterministic biome terrain from a single seed. Shared by the sim
/// (authority: where land/resources are) and render. No per-tile rows — both
/// sides recompute from the seed. Fixed-point throughout so every client agrees.
///
/// The lower word retains the original seed and preset; the upper word versions
/// new geography. Caches key on the complete value so saved worlds stay distinct.
#[derive(Clone, Copy, Debug)]
pub struct TerrainSample {
    pub height: Fx,
    pub moisture: Fx,
    pub biome: Biome,
}

const H_SCALE: Fx = crate::fx!("0.042");
const WARP_SCALE: Fx = crate::fx!("0.02");
const WARP_AMP: Fx = crate::fx!("9");
pub(crate) const SEA: Fx = crate::fx!("0.38");

// archipelago: large-scale blob mask that shatters the continent
const ISLAND_SCALE: Fx = crate::fx!("0.015");
// ridged-multifractal mountain ranges: fold the noise about its midline so
// crests chain into ranges instead of fbm blobs
const RIDGE_SCALE: Fx = crate::fx!("0.022");
const RIDGE_GAIN: Fx = crate::fx!("0.13");
// The massif envelope: a very low-frequency dome (wavelength ~110 tiles) that
// decides WHERE a range has mass. Ridges are multiplied by it, so a crest is
// texture on a mountain instead of a wall standing on open plain, and the
// skirt of the dome is the foothill belt.
const MASSIF_SCALE: Fx = crate::fx!("0.009");
const MASSIF_GAIN: Fx = crate::fx!("0.36");
// where the height field starts saturating instead of clipping
const SOFT_CAP: Fx = crate::fx!("0.88");
// terraced hill flanks (low-poly plateau stylization) — mesa country only:
// terracing is exactly what manufactures flat tops with sheer sides, so it is
// gated OUT of the massifs.
const TERRACE_LEVELS: Fx = crate::fx!("9");
const TERRACE_MIX: Fx = crate::fx!("0.30");

const BASE_MASK: u64 = 0x1FFF_FFFF;
const GENERATION_BIT: u64 = 1 << 31;

/// Original 32-bit seeds retain their generation bit, preset and base verbatim.
pub fn compose_seed(base: u64, preset: u8) -> u64 {
    let preset = preset as u64 & 0x3;
    (base & BASE_MASK) | (preset << 29) | GENERATION_BIT | (4u64 << 32)
}

pub fn seed_generation(seed: u64) -> u8 {
    if seed >> 32 != 0 { (seed >> 32) as u8 } else { (seed >> 31) as u8 }
}

pub fn seed_preset(seed: u64) -> u8 {
    ((seed >> 29) & 0x3) as u8
}

pub fn seed_base(seed: u64) -> u64 {
    seed & BASE_MASK
}

/// The preset bias a composed seed carries (render reads `elev_gain` from it).
pub fn seed_bias(seed: u64) -> MapBias {
    let mut bias = map_preset_by_index(seed_preset(seed) as i32).bias;
    if seed_generation(seed) == 0 {
        bias.mainland_gain = Fx::ZERO;
    }
    bias
}

/// Continentalness at a point: the tectonic crust elevation (the plate field is
/// the authority on where land is at all) plus a low-frequency noise warp that
/// keeps coastlines organic, faded to ocean at the map border so the camera's
/// backdrop disc always meets open sea.
const CONT_SCALE: Fx = crate::fx!("0.006");

fn smooth01(t: Fx) -> Fx {
    let t = t.clamp(Fx::ZERO, Fx::ONE);
    t * t * (crate::fx!("3") - crate::fx!("2") * t)
}

fn continent(plates: &Plates, geography: Option<&crate::geography::Geography>, base: u64, bias: MapBias, x: Fx, y: Fx) -> (Fx, PlateSample) {
    let p = plates.sample(x, y);
    let n = fbm(
        x * CONT_SCALE + Fx::from_num(53),
        y * CONT_SCALE + Fx::from_num(71),
        base ^ 0xc047,
        3,
    );
    if let Some(geography) = geography {
        return (geography.continentalness(V2::new(x, y), p.base, n), p);
    }
    // crust rides the plate, noise decides the shoreline's fingers and bays
    let c = p.base + (n - crate::fx!("0.5")) * crate::fx!("0.30");
    let cc = Fx::from_num(WORLD_SIZE) / Fx::from_num(2);
    let dx = x - cc;
    let dy = y - cc;
    let d2 = (dx * dx + dy * dy) / (cc * cc);
    // a weak central dome anchors a mainland so no seed rolls all-ocean
    let mut dome = (crate::fx!("0.9") - d2 * crate::fx!("1.3")).max(Fx::ZERO) * crate::fx!("0.30");
    if bias.mainland_gain > Fx::ZERO {
        let stretch = crate::fx!("0.82") + Fx::from_num(base % 7) * crate::fx!("0.06");
        let basin = (dx * dx * stretch + dy * dy / stretch) / (cc * cc);
        let shelf = (crate::fx!("0.9") - basin * crate::fx!("0.7")
            + (n - crate::fx!("0.5")) * crate::fx!("0.28"))
        .max(Fx::ZERO)
            * bias.mainland_gain;
        dome = dome.max(shelf);
    }
    let m = Fx::from_num(WORLD_SIZE);
    // the border fade is a min() of four ramps, which clips corner land into
    // rectangles; a noise offset and a smoothstep hide the frame
    let jag = (fbm(
        x * crate::fx!("0.05"),
        y * crate::fx!("0.05"),
        base ^ 0x3f19,
        2,
    ) - crate::fx!("0.5"))
        * crate::fx!("18");
    let e = ((x.min(y).min(m - x).min(m - y) + jag) / crate::fx!("34")).clamp(Fx::ZERO, Fx::ONE);
    let edge = e * e * (crate::fx!("3") - crate::fx!("2") * e);
    let c = (c.max(dome) + crate::fx!("0.335")) * edge;
    (c.clamp(Fx::ZERO, crate::fx!("1.2")), p)
}

// continentalness -> base elevation: ocean floor, shelf, a STEEP coast
// segment (fjords/cliff coasts under the domain warp), then gently rising
// interior. The 0.44..0.52 jump is where the waterline (SEA 0.38) crosses.
const SPL_CONT: &[(Fx, Fx)] = &[
    (crate::fx!("0"), crate::fx!("0.05")),
    (crate::fx!("0.34"), crate::fx!("0.16")),
    (crate::fx!("0.48"), crate::fx!("0.3")),
    (crate::fx!("0.58"), crate::fx!("0.43")),
    (crate::fx!("0.72"), crate::fx!("0.47")),
    (crate::fx!("0.92"), crate::fx!("0.52")),
    (crate::fx!("1.2"), crate::fx!("0.6")),
];
// erosion -> relief amplitude: ancient eroded shields are FLAT, young
// terrain is mountainous (Minecraft 1.18's diversity lever — flat plains
// seeds and alpine seeds from the same algorithm)
const SPL_ERO: &[(Fx, Fx)] = &[
    (crate::fx!("0"), crate::fx!("0.5")),
    (crate::fx!("0.35"), crate::fx!("0.34")),
    (crate::fx!("0.6"), crate::fx!("0.16")),
    (crate::fx!("1"), crate::fx!("0.06")),
];
const ERO_SCALE: Fx = crate::fx!("0.012");

/// The raw height field. Continentalness (crust + noise) picks the base
/// elevation, the massif envelope decides where a range has MASS, erosion
/// picks how much relief sits on it, and the ridged fold — multiplied by that
/// envelope — supplies crests and saddles ON that mass rather than instead of it.
/// Domain warp distorts everything organically; terraces stylize the mesa
/// country outside the massifs. The worldgrid pipeline then erodes, floods and
/// carves this shape.
pub(crate) fn height_at(
    plates: &Plates,
    geography: Option<&crate::geography::Geography>,
    base: u64,
    bias: MapBias,
    modern: bool,
    x: Fx,
    y: Fx,
) -> Fx {
    let island_gain = bias.island_gain;
    let half = crate::fx!("0.5");
    let two = crate::fx!("2");
    let wx = (fbm(x * WARP_SCALE, y * WARP_SCALE, base ^ 0x1b56, 3) - half) * two * WARP_AMP;
    let wy = (fbm(
        x * WARP_SCALE + Fx::from_num(31),
        y * WARP_SCALE + Fx::from_num(17),
        base ^ 0x77c1,
        3,
    ) - half)
        * two
        * WARP_AMP;

    let (c, plate) = continent(
        plates,
        geography,
        base,
        bias,
        x + wx * crate::fx!("0.4"),
        y + wy * crate::fx!("0.4"),
    );
    let ero = fbm(
        (x + wx) * ERO_SCALE + Fx::from_num(211),
        (y + wy) * ERO_SCALE + Fx::from_num(97),
        base ^ 0xe705,
        3,
    );
    let detail = fbm((x + wx) * H_SCALE, (y + wy) * H_SCALE, base, 5) - half;
    let rn = fbm(
        (x + wx) * RIDGE_SCALE,
        (y + wy) * RIDGE_SCALE,
        base ^ 0x71d6,
        4,
    );
    let folded = Fx::ONE - (rn * two - Fx::ONE).abs();
    let pv = folded * folded;

    let shelf_h = spline(SPL_CONT, c);
    let sea = SEA + bias.sea_shift;
    let shelf_h = if modern && shelf_h > sea {
        sea + (shelf_h - sea) * bias.relief_gain
    } else {
        shelf_h
    };
    // A range has to have MASS before it can have a crest: a broad dome along
    // the orogenic seam, faded out over water so the ocean ring survives.
    let mn = fbm(
        (x + wx) * MASSIF_SCALE,
        (y + wy) * MASSIF_SCALE,
        base ^ 0x4d55,
        3,
    );
    let land_gate = ((shelf_h - crate::fx!("0.34")) * crate::fx!("6")).clamp(Fx::ZERO, Fx::ONE);
    let massif = smooth01((mn - crate::fx!("0.44")) * crate::fx!("3.2"))
        * (crate::fx!("0.35") + smooth01(plate.belt * crate::fx!("2.5")) * crate::fx!("0.65"))
        * land_gate;
    let upland = geography.map_or(Fx::ZERO, |geography| geography.uplift(V2::new(x+wx,y+wy),c,base,bias.relief_gain));
    let base_h = shelf_h + upland * (Fx::ONE-island_gain) + massif * MASSIF_GAIN * bias.relief_gain;
    // young crust carries alpine relief, shield interiors are worn flat
    let amp = (spline(SPL_ERO, ero) + plate.belt * crate::fx!("0.55")) * bias.relief_gain;
    // land carries the full relief budget; the sea floor stays calm so the
    // coast contour comes from continentalness, not detail noise
    let landness =
        ((base_h - crate::fx!("0.3")) * crate::fx!("7")).clamp(crate::fx!("0.25"), Fx::ONE);
    // ridges belong to the orogenic seam; away from it they fade to gentle swell
    let ridge_w = crate::fx!("0.35") + plate.belt * crate::fx!("1.6");
    let mut h = base_h
        + (detail * crate::fx!("0.8") + pv * massif * RIDGE_GAIN * crate::fx!("4") * ridge_w)
            * amp
            * landness;

    // terraced flanks OUTSIDE the massifs: mesa and plateau country only
    let band = ((h - crate::fx!("0.54")) * crate::fx!("14"))
        .clamp(Fx::ZERO, Fx::ONE)
        .min(((crate::fx!("0.74") - h) * crate::fx!("14")).clamp(Fx::ZERO, Fx::ONE))
        * (Fx::ONE - massif);
    if band > Fx::ZERO {
        let t = h * TERRACE_LEVELS;
        let fl = t.floor();
        let fr = t - fl;
        let s = fr * fr * (crate::fx!("3") - crate::fx!("2") * fr);
        let stepped = (fl + s * s) / TERRACE_LEVELS;
        h += (stepped - h) * TERRACE_MIX * band;
    }
    // a hard clamp at the ceiling shears every big massif into a flat mesa top
    // — saturate smoothly so summits stay summits
    h = h.max(Fx::ZERO);
    if h > SOFT_CAP {
        let over = h - SOFT_CAP;
        h = SOFT_CAP + over / (Fx::ONE + over * crate::fx!("8"));
    }
    h = h.min(Fx::ONE);

    if island_gain > Fx::ZERO {
        let mask = fbm(
            x * ISLAND_SCALE + Fx::from_num(7),
            y * ISLAND_SCALE + Fx::from_num(13),
            base ^ 0x15a7,
            3,
        );
        // blobs keep their height; the straits between them sink to sea floor
        let blob = ((mask - crate::fx!("0.12")) * crate::fx!("1.9")).clamp(Fx::ZERO, Fx::ONE);
        h *= Fx::ONE - island_gain + island_gain * blob;
        if upland > Fx::ZERO {
            let emerged = smooth01((h-sea)/crate::fx!("0.08"));
            h += upland * emerged * island_gain;
            if h > SOFT_CAP {
                let over = h-SOFT_CAP;
                h = SOFT_CAP + over/(Fx::ONE+over*crate::fx!("8"));
            }
        }
    }
    h
}

/// One tile/point sample of the generated world. Heights interpolate
/// bilinearly between the worldgrid's eroded + river-carved corner field;
/// biome and moisture are per-tile lookups. All the heavy lifting
/// (erosion, depression filling, drainage rivers, moisture BFS, Whittaker
/// classification) happened once in `worldgrid::build` — this is O(1).
pub fn sample_terrain(seed: u64, x: Fx, y: Fx) -> TerrainSample {
    let grid = crate::worldgrid::world_grid(seed);
    let height = crate::worldgrid::height_bilinear(grid, x, y);
    let (biome, moisture) = crate::worldgrid::tile_lookup(grid, x, y);
    TerrainSample {
        height,
        moisture,
        biome,
    }
}

pub fn is_land(seed: u64, x: Fx, y: Fx) -> bool {
    let grid=crate::worldgrid::world_grid(seed);
    if let Some(surface)=grid.surface() {
        return biome_passable(grid.biome[crate::worldgrid::tile_index(x,y)])
            && surface.sample(V2::new(x,y)).depth() < crate::fx!("0.3");
    }
    biome_passable(grid.biome[crate::worldgrid::tile_index(x,y)])
        && grid.channels().is_none_or(|field|!field.deep_at(V2::new(x,y)))
}

const ADJ4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Walkable land with the OPEN SEA on at least one orthogonal neighbour — the
/// seacoast, not any waterside (a lakeshore is not a coast).
pub fn is_coastal(seed: u64, x: Fx, y: Fx) -> bool {
    if !is_land(seed, x, y) {
        return false;
    }
    ADJ4.iter().any(|(dx, dy)| {
        crate::biomes::biome_sailable(
            sample_terrain(seed, x + Fx::from_num(*dx), y + Fx::from_num(*dy)).biome,
        )
    })
}

/// Tiles of an odd square footprint centred on the tile under (x, y).
pub fn footprint_tiles(footprint: i32, x: Fx, y: Fx) -> Vec<Tile> {
    let (cx, cy) = (x.floor().to_num::<i32>(), y.floor().to_num::<i32>());
    let r = footprint / 2;
    (0..footprint)
        .flat_map(|i| (0..footprint).map(move |j| Tile::new(cx - r + i, cy - r + j)))
        .collect()
}

/// Steepest ground a foundation may sit on. A third of the cliff threshold, so
/// there is a real band that is walkable but not buildable.
pub const BUILD_SLOPE_MAX: Fx = crate::fx!("0.35");
/// How much the ground may rise across a whole footprint. A building has ONE
/// foundation plane; past this the walls stand in mid-air on the low side.
pub const FOUNDATION_RELIEF: Fx = crate::fx!("0.60");

/// Rise from the lowest to the highest point of the meshed surface under a
/// footprint — what a single foundation plane has to hide.
pub fn footprint_relief(seed: u64, footprint: i32, x: Fx, y: Fx) -> Fx {
    let g = crate::worldgrid::world_grid(seed);
    let gain = crate::terrain::seed_bias(seed).elev_gain;
    let half = crate::fx!("0.5");
    let (mut lo, mut hi) = (Fx::MAX, Fx::MIN);
    for t in footprint_tiles(footprint, x, y) {
        let i = crate::worldgrid::tile_index(Fx::from_num(t.tx) + half, Fx::from_num(t.ty) + half);
        let s = g.surface().map_or_else(||crate::terrain::surface_height(g.tile_h[i], gain),
            |surface|surface.sample(V2::new(Fx::from_num(t.tx)+half,Fx::from_num(t.ty)+half)).ground);
        lo = lo.min(s);
        hi = hi.max(s);
    }
    if hi < lo { Fx::ZERO } else { hi - lo }
}

/// The two movement domains. A hull and a walker read the SAME A* over
/// different passability grids; nothing else about them differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Domain {
    Land,
    Sea,
}

impl Domain {
    /// How tight a smoothed path leg has to be for a mover here. Land is
    /// SAMPLED, exactly as every march in the game has always been measured — a
    /// man shaving a tenth of a tile off a wall corner is invisible. The sea is
    /// EXACT: `movement` walks whatever waypoints it is handed with no terrain
    /// test at all, so the same tenth of a tile is a hull standing on a headland
    /// and nothing downstream ever puts it back.
    pub fn smoothing(self) -> crate::pathfinding::Smoothing {
        match self {
            Domain::Land => crate::pathfinding::Smoothing::Sampled,
            Domain::Sea => crate::pathfinding::Smoothing::Exact,
        }
    }
}

/// Tile-space passability for one domain — the single place a closure-building
/// call site should go to decide what its mover may enter.
pub fn domain_passable(seed: u64, domain: Domain, tx: i32, ty: i32) -> bool {
    match domain {
        Domain::Land => is_passable(seed, tx, ty),
        Domain::Sea => is_sailable(seed, tx, ty),
    }
}

pub fn domain_point_passable(seed: u64, domain: Domain, point: V2) -> bool {
    if !domain_passable(seed, domain, point.x.floor().to_num(), point.y.floor().to_num()) {
        return false;
    }
    let grid=crate::worldgrid::world_grid(seed);
    if let Some(surface)=grid.surface() {
        return surface.point_passable(domain, point);
    }
    grid.channels().is_none_or(|field|
        !field.affected(point) || field.deep_at(point) == (domain == Domain::Sea))
}

pub fn domain_segment_clear(seed: u64, domain: Domain, from: V2, to: V2) -> bool {
    if !domain_point_passable(seed, domain, from) || !domain_point_passable(seed, domain, to) {
        return false;
    }
    if let Some(surface)=crate::worldgrid::world_grid(seed).surface() {
        return crate::pathfinding::clear_straight_line(&|x,y|domain_passable(seed,domain,x,y),from,to)
            && surface.segment_passable(domain, from, to);
    }
    crate::pathfinding::clear_straight_line(&|x, y| domain_passable(seed, domain, x, y), from, to)
        && crate::worldgrid::world_grid(seed).channels()
            .is_none_or(|field| field.segment_clear(from, to, domain == Domain::Sea))
}

/// Tile-space passability for the pathfinder: in-bounds land at the tile centre.
pub fn is_passable(seed: u64, tx: i32, ty: i32) -> bool {
    if tx < 0 || ty < 0 || tx >= WORLD_SIZE || ty >= WORLD_SIZE {
        return false;
    }
    passable_grid(seed)[(ty * WORLD_SIZE + tx) as usize]
}

/// Per-seed passability bitmap, computed once and leaked (a process touches a
/// handful of seeds at most). Terrain sampling is fbm noise — pricey enough
/// that the old compute-per-call `is_passable` dominated A*-heavy profiles.
/// A thread-local memo of the last seed keeps the hot path lock-free.
pub fn passable_grid(seed: u64) -> &'static [bool] {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    const EMPTY: &[bool] = &[];
    thread_local! {
        static LAST: Cell<(u64, &'static [bool])> = const { Cell::new((u64::MAX, EMPTY)) };
    }
    let (last_seed, last_grid) = LAST.with(|c| c.get());
    if last_seed == seed && !last_grid.is_empty() {
        return last_grid;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static [bool]>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static [bool] = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let mut v = vec![false; (WORLD_SIZE * WORLD_SIZE) as usize];
            for ty in 0..WORLD_SIZE {
                for tx in 0..WORLD_SIZE {
                    v[(ty * WORLD_SIZE + tx) as usize] = is_land(
                        seed,
                        Fx::from_num(tx) + crate::fx!("0.5"),
                        Fx::from_num(ty) + crate::fx!("0.5"),
                    );
                }
            }
            let leaked: &'static [bool] = Box::leak(v.into_boxed_slice());
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, grid)));
    grid
}

/// Per-seed BUILDABLE bitmap (biome_buildable: excludes water, mountains,
/// cliffs AND fords — fords stay walkable chokepoints, never tower platforms),
/// cached+leaked like `passable_grid`.
pub fn buildable_grid(seed: u64) -> &'static [bool] {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    const EMPTY: &[bool] = &[];
    thread_local! {
        static LAST: Cell<(u64, &'static [bool])> = const { Cell::new((u64::MAX, EMPTY)) };
    }
    let (last_seed, last_grid) = LAST.with(|c| c.get());
    if last_seed == seed && !last_grid.is_empty() {
        return last_grid;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static [bool]>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static [bool] = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let half = crate::fx!("0.5");
            let mut v = vec![false; (WORLD_SIZE * WORLD_SIZE) as usize];
            for ty in 0..WORLD_SIZE {
                for tx in 0..WORLD_SIZE {
                    let b = sample_terrain(seed, Fx::from_num(tx) + half, Fx::from_num(ty) + half)
                        .biome;
                    v[(ty * WORLD_SIZE + tx) as usize] = crate::biomes::biome_buildable(b)
                        && crate::worldgrid::world_grid(seed).channels().is_none_or(|field| {
                            (0..=2).all(|y| (0..=2).all(|x| {
                                let point = V2::new(Fx::from_num(tx) + Fx::from_num(x) * half,
                                    Fx::from_num(ty) + Fx::from_num(y) * half);
                                let grid=crate::worldgrid::world_grid(seed);
                                grid.surface().map_or_else(|| !field.affected(point) || field.water_at(point) > Fx::ZERO,
                                    |surface|surface.sample(point).water.is_none())
                            }))
                        });
                }
            }
            let leaked: &'static [bool] = Box::leak(v.into_boxed_slice());
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, grid)));
    grid
}

/// Per-seed movement-cost grid: what one tile of this ground costs a walker.
/// Clamped at 1 so the pathfinder's octile heuristic stays admissible — the
/// "fast" biomes (a dry wadi bed, a salt pan) are fast because everything
/// around them drags, not because they cost less than open ground.
pub fn move_cost_grid(seed: u64) -> &'static [Fx] {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    const EMPTY: &[Fx] = &[];
    thread_local! {
        static LAST: Cell<(u64, &'static [Fx])> = const { Cell::new((u64::MAX, EMPTY)) };
    }
    let (last_seed, last_grid) = LAST.with(|c| c.get());
    if last_seed == seed && !last_grid.is_empty() {
        return last_grid;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static [Fx]>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static [Fx] = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let world = crate::worldgrid::world_grid(seed);
            let v: Vec<Fx> = world
                .biome
                .iter()
                .zip(world.slope.iter())
                .map(|(&b, &s)| {
                    let c = crate::biomes::move_cost_mul(b);
                    let c = if c >= Fx::MAX { Fx::ONE } else { c };
                    // a climb costs before it is forbidden, so a low saddle is
                    // the cheap route out of a range with no special case
                    (c * (Fx::ONE + s * crate::worldgrid::CLIMB_COST)).max(Fx::ONE)
                })
                .collect();
            let leaked: &'static [Fx] = Box::leak(v.into_boxed_slice());
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, grid)));
    grid
}

/// What entering tile (tx, ty) costs a walker, 1 = open ground.
pub fn move_cost_at(seed: u64, tx: i32, ty: i32) -> Fx {
    if tx < 0 || ty < 0 || tx >= WORLD_SIZE || ty >= WORLD_SIZE {
        return Fx::ONE;
    }
    move_cost_grid(seed)[(ty * WORLD_SIZE + tx) as usize]
}

/// Tile-space buildability (in-bounds + buildable biome).
pub fn is_buildable_tile(seed: u64, tx: i32, ty: i32) -> bool {
    if tx < 0 || ty < 0 || tx >= WORLD_SIZE || ty >= WORLD_SIZE {
        return false;
    }
    buildable_grid(seed)[(ty * WORLD_SIZE + tx) as usize]
}

/// Per-seed water bitmap: every tile a hull floats on — sea, shelf, river and
/// lake alike. A lake is included on purpose and its own water region traps a
/// skiff inside it, which is the correct answer for free; fords are LAND, so a
/// ford severs a river for a hull exactly as a river severs a road for a walker.
/// Cached and leaked like `passable_grid`, with its OWN last-seed cell — one
/// cell shared between domains would thrash on every A* expansion.
pub fn sailable_grid(seed: u64) -> &'static [bool] {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    const EMPTY: &[bool] = &[];
    thread_local! {
        static LAST: Cell<(u64, &'static [bool])> = const { Cell::new((u64::MAX, EMPTY)) };
    }
    let (last_seed, last_grid) = LAST.with(|c| c.get());
    if last_seed == seed && !last_grid.is_empty() {
        return last_grid;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static [bool]>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static [bool] = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let world = crate::worldgrid::world_grid(seed);
            let v: Vec<bool> = world
                .biome
                .iter()
                .enumerate()
                .map(|(i,&b)| crate::biomes::biome_is_water(b) && world.surface().is_none_or(|surface|
                    surface.point_passable(Domain::Sea, V2::new(Fx::from_num(i%WORLD_SIZE as usize)+crate::fx!("0.5"),
                        Fx::from_num(i/WORLD_SIZE as usize)+crate::fx!("0.5")))))
                .collect();
            let leaked: &'static [bool] = Box::leak(v.into_boxed_slice());
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, grid)));
    grid
}

/// Tile-space passability for a hull: in-bounds water of any kind.
pub fn is_sailable(seed: u64, tx: i32, ty: i32) -> bool {
    if tx < 0 || ty < 0 || tx >= WORLD_SIZE || ty >= WORLD_SIZE {
        return false;
    }
    sailable_grid(seed)[(ty * WORLD_SIZE + tx) as usize]
}

/// True open water — the Fishing Hut's shoreline test. NOT the same as
/// "impassable" (cliffs and mountains are impassable but dry).
pub fn is_water_tile(seed: u64, tx: i32, ty: i32) -> bool {
    is_sailable(seed, tx, ty)
}

/// Connected-water-body id per tile (flood over `sailable_grid`), the naval twin
/// of `region_grid`. `u16::MAX` = dry. A lake gets its own id, so a lake skiff is
/// trapped in its lake with no special case anywhere.
pub fn water_region_grid(seed: u64) -> &'static [u16] {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    const EMPTY: &[u16] = &[];
    thread_local! {
        static LAST: Cell<(u64, &'static [u16])> = const { Cell::new((u64::MAX, EMPTY)) };
    }
    let (last_seed, last_grid) = LAST.with(|c| c.get());
    if last_seed == seed && !last_grid.is_empty() {
        return last_grid;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static [u16]>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static [u16] = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let leaked: &'static [u16] =
                Box::leak(flood_regions(seed, Domain::Sea, sailable_grid(seed)).into_boxed_slice());
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, grid)));
    grid
}

/// Water-body id at a world position (`u16::MAX` = dry tile).
pub fn water_region_at(seed: u64, x: Fx, y: Fx) -> u16 {
    let tx = x.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    let ty = y.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    water_region_grid(seed)[(ty * WORLD_SIZE + tx) as usize]
}

/// The map's biggest connected body of water — the ocean every coast shares.
/// Measured to hold 97-100% of all salt water on every preset, so "the sea" is
/// one place and a harbour on it can reach every other harbour on it.
pub fn main_water_body(seed: u64) -> u16 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static BODIES: OnceLock<Mutex<HashMap<u64, u16>>> = OnceLock::new();
    let m = BODIES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut m = m.lock().unwrap();
    *m.entry(seed)
        .or_insert_with(|| largest_region(water_region_grid(seed)))
}

/// Can a hull floating at `from` ever work at `to`? The naval twin of
/// `node_reachable`, and MANDATORY rather than nice-to-have: without it an
/// unreachable naval order floods the whole ocean looking for a route.
pub fn sea_reachable(seed: u64, from: V2, to: V2) -> bool {
    let body = water_region_at(seed, from.x, from.y);
    if body == u16::MAX {
        return true; // hull on a weird tile: do not over-filter
    }
    let grid = water_region_grid(seed);
    let tx = to.x.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    let ty = to.y.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (nx, ny) = (tx + dx, ty + dy);
            if nx < 0 || ny < 0 || nx >= WORLD_SIZE || ny >= WORLD_SIZE {
                continue;
            }
            if grid[(ny * WORLD_SIZE + nx) as usize] == body {
                return true;
            }
        }
    }
    false
}

/// 4-connected component labelling over a tile mask. `u16::MAX` = not in the
/// mask. Ids are assigned in raster order of each component's first tile, so
/// the labelling is a pure function of the mask.
fn flood_regions(seed: u64,domain:Domain,mask: &[bool]) -> Vec<u16> {
    let field=crate::worldgrid::world_grid(seed).channels();
    let surface=crate::worldgrid::world_grid(seed).surface();
    let directions:&[(i32,i32)]=if field.is_some(){&[(1,0),(-1,0),(0,1),(0,-1),(-1,-1),(-1,1),(1,-1),(1,1)]}else{&ADJ4};
    let center=|x:i32,y:i32|V2::new(Fx::from_num(x)+crate::fx!("0.5"),Fx::from_num(y)+crate::fx!("0.5"));
    let n = (WORLD_SIZE * WORLD_SIZE) as usize;
    let mut v = vec![u16::MAX; n];
    let mut next_region: u16 = 0;
    let mut stack: Vec<i32> = Vec::new();
    for start in 0..n {
        if !mask[start] || v[start] != u16::MAX {
            continue;
        }
        let region = next_region;
        next_region += 1;
        v[start] = region;
        stack.push(start as i32);
        while let Some(idx) = stack.pop() {
            let (tx, ty) = (idx % WORLD_SIZE, idx / WORLD_SIZE);
            for &(dx, dy) in directions {
                let (nx, ny) = (tx + dx, ty + dy);
                if nx < 0 || ny < 0 || nx >= WORLD_SIZE || ny >= WORLD_SIZE {
                    continue;
                }
                let ni = (ny * WORLD_SIZE + nx) as usize;
                if mask[ni] && v[ni] == u16::MAX {
                    if dx!=0&&dy!=0&&(!mask[(ty*WORLD_SIZE+nx)as usize]||!mask[(ny*WORLD_SIZE+tx)as usize]) {continue}
                    if let Some(surface)=surface {
                        if !surface.segment_passable(domain, center(tx,ty), center(nx,ny)) {continue}
                    } else if field.is_some_and(|field|!field.segment_clear(center(tx,ty),center(nx,ny),domain==Domain::Sea)){continue}
                    v[ni] = region;
                    stack.push(ni as i32);
                }
            }
        }
    }
    v
}

/// Per-region tile counts, indexed by region id.
fn region_sizes(grid: &[u16]) -> Vec<u32> {
    let mut counts: Vec<u32> = Vec::new();
    for &r in grid {
        if r == u16::MAX {
            continue;
        }
        let i = r as usize;
        if i >= counts.len() {
            counts.resize(i + 1, 0);
        }
        counts[i] += 1;
    }
    counts
}

/// Biggest region in a labelling; ties break to the lowest id.
fn largest_region(grid: &[u16]) -> u16 {
    let counts = region_sizes(grid);
    let mut best = (0u16, 0u32);
    for (r, &c) in counts.iter().enumerate() {
        if c > best.1 {
            best = (r as u16, c);
        }
    }
    best.0
}

/// Connected-region id per tile (flood fill over `passable_grid`), cached per
/// seed like the grids above. `u16::MAX` = impassable. Lets gameplay ask
/// "can this unit ever walk there?" in O(1) — the cure for gatherers
/// ping-ponging between nodes on islands they can never reach.
pub fn region_grid(seed: u64) -> &'static [u16] {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    const EMPTY: &[u16] = &[];
    thread_local! {
        static LAST: Cell<(u64, &'static [u16])> = const { Cell::new((u64::MAX, EMPTY)) };
    }
    let (last_seed, last_grid) = LAST.with(|c| c.get());
    if last_seed == seed && !last_grid.is_empty() {
        return last_grid;
    }

    static GRIDS: OnceLock<Mutex<HashMap<u64, &'static [u16]>>> = OnceLock::new();
    let grids = GRIDS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = grids.lock().unwrap();
    let grid: &'static [u16] = match g.get(&seed) {
        Some(&grid) => grid,
        None => {
            let leaked: &'static [u16] =
                Box::leak(flood_regions(seed, Domain::Land, passable_grid(seed)).into_boxed_slice());
            g.insert(seed, leaked);
            leaked
        }
    };
    LAST.with(|c| c.set((seed, grid)));
    grid
}

/// Region id at a world position (`u16::MAX` = impassable tile).
pub fn region_at(seed: u64, x: Fx, y: Fx) -> u16 {
    let tx = x.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    let ty = y.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    region_grid(seed)[(ty * WORLD_SIZE + tx) as usize]
}

/// Can a walker standing at `from` ever harvest a node at `node`? True when the
/// node's tile — or any neighbouring tile (coastal fish sit on water, harvested
/// from the adjacent shore) — shares the walker's connected region.
pub fn node_reachable(seed: u64, from: V2, node: V2) -> bool {
    let region = region_at(seed, from.x, from.y);
    if region == u16::MAX {
        return true; // walker on a weird tile: do not over-filter
    }
    let grid = region_grid(seed);
    let tx = node.x.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    let ty = node.y.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (nx, ny) = (tx + dx, ty + dy);
            if nx < 0 || ny < 0 || nx >= WORLD_SIZE || ny >= WORLD_SIZE {
                continue;
            }
            if grid[(ny * WORLD_SIZE + nx) as usize] == region {
                return true;
            }
        }
    }
    false
}

/// THE vertical scale of the world, in world units per unit of height field.
/// One monotone function of the height field and nothing else — a biome label
/// can never move a vertex, so a label flip can never raise a wall.
///
/// Water renders as a flat SEA SURFACE (short shoreline shelf, then constant
/// level): the sea is a body of water, not a terrain dent — and the backdrop
/// ocean disc (`environment::OCEAN_Y`) must stay strictly below it.
///
/// Above the waterline the curve is cubic: gentle in the lowlands, severe near
/// a summit, so the same height step reads as a shallow plain low down and a
/// steep face high up.
const SURF_A: Fx = crate::fx!("2.5");
const SURF_B: Fx = crate::fx!("5");
const SURF_C: Fx = crate::fx!("20");

pub fn surface_height(h: Fx, elev_gain: Fx) -> Fx {
    if h < SEA {
        let shelf = ((SEA - h) / crate::fx!("0.05")).min(Fx::ONE);
        return crate::fx!("-0.2") * shelf - crate::fx!("0.015");
    }
    let u = h - SEA;
    let u2 = u * u;
    (u * SURF_A + u2 * SURF_B + u2 * u * SURF_C) * elev_gain
}

pub fn water_surface_at(seed: u64, x: Fx, y: Fx) -> Option<Fx> {
    let grid = crate::worldgrid::world_grid(seed);
    if let Some(surface)=grid.surface() { return surface.sample(V2::new(x,y)).water; }
    let i = crate::worldgrid::tile_index(x, y);
    if !crate::biomes::biome_is_water(grid.biome[i]) {
        return None;
    }
    Some(if seed_generation(seed) == 0 {
        crate::fx!("-0.015")
    } else {
        surface_height(if grid.biome[i]==Biome::River {grid.channels().map_or(grid.water_level[i],|f|f.water_height(V2::new(x,y)))}else{grid.water_level[i]}, seed_bias(seed).elev_gain)
    })
}

pub fn ground_surface_at(seed: u64, x: Fx, y: Fx) -> Fx {
    let grid=crate::worldgrid::world_grid(seed);
    grid.surface().map_or_else(|| surface_height(crate::worldgrid::height_bilinear(grid,x,y),seed_bias(seed).elev_gain),
        |surface| surface.sample(V2::new(x,y)).ground)
}

#[derive(Clone, Copy, Debug)]
pub struct ScatteredNode {
    pub pos: V2,
    pub res_type: ResourceType,
    pub yield_: i32,
    /// Stock regained per economy tick. Zero is a finite deposit — a felled
    /// wood, a mined-out seam, a hunted herd. A fishery is not: a school swims
    /// back, which is what makes fishing a flow rather than a stock.
    pub regen: i32,
}

/// Soil fertility (0..1) at a world position — what a farm yields there.
pub fn fertility_at(seed: u64, x: Fx, y: Fx) -> Fx {
    let g = crate::worldgrid::world_grid(seed);
    g.fertility[crate::worldgrid::tile_index(x, y)]
}

/// Ore potential (0..1) — how mineralized the rock under a position is.
pub fn ore_at(seed: u64, x: Fx, y: Fx) -> Fx {
    let g = crate::worldgrid::world_grid(seed);
    g.ore[crate::worldgrid::tile_index(x, y)]
}

/// World-space rise per tile of the meshed surface — what the camera shows as
/// steepness IS this number, and it is what decides the Cliff/Mountain label.
pub fn slope_at(seed: u64, x: Fx, y: Fx) -> Fx {
    let g = crate::worldgrid::world_grid(seed);
    g.slope[crate::worldgrid::tile_index(x, y)]
}

/// Orogenic belt weight (0..1) — the rock's identity under a position.
pub fn belt_at(seed: u64, x: Fx, y: Fx) -> Fx {
    let g = crate::worldgrid::world_grid(seed);
    g.belt[crate::worldgrid::tile_index(x, y)]
}

/// Mean annual temperature (0 cold .. 1 hot) at a world position.
pub fn temp_at(seed: u64, x: Fx, y: Fx) -> Fx {
    let g = crate::worldgrid::world_grid(seed);
    g.temp[crate::worldgrid::tile_index(x, y)]
}

/// The climate regime this seed's world belongs to.
pub fn world_climate(seed: u64) -> &'static crate::climate::ClimateArchetype {
    crate::worldgrid::world_grid(seed).climate
}

/// Everything a scatter rule is allowed to know about a candidate tile. Node
/// placement reads GEOLOGY and CLIMATE, not just the biome label: gold follows
/// the mineralized belts, herds follow the grazing, timber follows the rain.
#[derive(Clone, Copy, Debug)]
pub struct NodeSite {
    pub generation: u8,
    pub biome: Biome,
    pub ore: Fx,
    pub fertility: Fx,
    pub precip: Fx,
    pub temp: Fx,
    pub height: Fx,
    /// World-space rise per tile — the same number the camera renders as
    /// steepness and the pathfinder charges for, so a deposit that reads as
    /// clinging to a scarp really is on one.
    pub slope: Fx,
    /// The water body this tile borders, if any — a shore's fishery depends on
    /// whether it faces the open sea, a lake or a river.
    pub adjacent_water: Option<Biome>,
}

pub fn node_site(seed: u64, x: Fx, y: Fx) -> NodeSite {
    let s = sample_terrain(seed, x, y);
    let mut adjacent_water = None;
    for (dx, dy) in ADJ4 {
        let b = sample_terrain(seed, x + Fx::from_num(dx), y + Fx::from_num(dy)).biome;
        if crate::biomes::biome_is_water(b) {
            // a lake or river beside the tile beats the open sea behind it
            adjacent_water = match adjacent_water {
                Some(Biome::Lake) => Some(Biome::Lake),
                Some(prev)
                    if crate::biomes::biome_is_fresh_water(prev)
                        && !crate::biomes::biome_is_fresh_water(b) =>
                {
                    Some(prev)
                }
                _ => Some(b),
            };
        }
    }
    NodeSite {
        generation: seed_generation(seed),
        biome: s.biome,
        ore: ore_at(seed, x, y),
        fertility: fertility_at(seed, x, y),
        precip: s.moisture,
        temp: temp_at(seed, x, y),
        height: s.height,
        slope: slope_at(seed, x, y),
        adjacent_water,
    }
}

/// Which surface a rule places on. `Water` was `coastal_only`, which resolved
/// through `is_coastal` to the LAND beside the sea: every "fishery" the
/// generator has ever placed stood on a beach, so the fishing hut's aura, the
/// water-node harvest branch and the fish-school mesh were all unreachable code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScatterDomain {
    Land,
    Water,
}

/// One scatter rule: node budget, yield, terrain fitness, and movement domain.
/// `clustered` modulates fitness with a grove-mask noise so the kind lands
/// in clumps (forests as woods, not uniform confetti). `patch` places each
/// accepted site as a tight cluster of min..=max nodes (AoE-style mines —
/// gold/stone read as one deposit, not strewn singles).
#[derive(Clone, Copy)]
pub struct ScatterRule {
    pub res_type: ResourceType,
    pub count: i32,
    pub yield_: i32,
    pub density: fn(&NodeSite) -> Fx,
    pub domain: ScatterDomain,
    /// Per economy tick, for a stock that grows back. 0 on every land rule.
    pub regen: i32,
    pub clustered: bool,
    pub settle_on_flat_ground: bool,
    pub patch: (i32, i32),
}

const GROVE_SCALE: Fx = crate::fx!("0.07");
const GROVE_T: Fx = crate::fx!("0.55");
const GROVE_BOOST: Fx = crate::fx!("2.2");
const GROVE_CUT: Fx = crate::fx!("0.12");

struct ScatterMass {
    tree: Vec<u128>,
    weight: Vec<u64>,
    total: u128,
}

impl ScatterMass {
    fn new(weight: Vec<u64>) -> Self {
        let mut tree = vec![0; weight.len() + 1];
        for (i, &value) in weight.iter().enumerate() {
            tree[i + 1] = u128::from(value);
        }
        for i in 1..tree.len() {
            let parent = i + (i & i.wrapping_neg());
            if parent < tree.len() {
                tree[parent] += tree[i];
            }
        }
        let total = weight.iter().map(|&value| u128::from(value)).sum();
        Self {
            tree,
            weight,
            total,
        }
    }

    fn pick(&self, random: &mut Rng) -> usize {
        self.index(scatter_ticket(random, self.total))
    }

    fn index(&self, mut target: u128) -> usize {
        let mut index = 0;
        let mut step = self.weight.len().next_power_of_two();
        while step != 0 {
            let next = index + step;
            if next < self.tree.len() && self.tree[next] <= target {
                target -= self.tree[next];
                index = next;
            }
            step >>= 1;
        }
        index
    }

    fn remove(&mut self, index: usize) {
        let value = std::mem::take(&mut self.weight[index]);
        self.total -= u128::from(value);
        let mut i = index + 1;
        while i < self.tree.len() {
            self.tree[i] -= u128::from(value);
            i += i & i.wrapping_neg();
        }
    }
}

fn scatter_ticket(random: &mut Rng, total: u128) -> u128 {
    // Even maximum positive Fx weights over the whole grid, multiplied by
    // a 32-bit draw, fit in u128; their sum need not fit in u64.
    (u128::from(random.next_u32()) * total) >> 32
}

fn scatter_emit(
    seed: u64,
    index: usize,
    rule: &ScatterRule,
    mass: &mut ScatterMass,
    random: &mut Rng,
    out: &mut Vec<ScatteredNode>,
) {
    mass.remove(index);
    let mut x = Fx::from_num(index % WORLD_SIZE as usize) + random.next_fx();
    let mut y = Fx::from_num(index / WORLD_SIZE as usize) + random.next_fx();
    let domain=match rule.domain {ScatterDomain::Land=>Domain::Land,ScatterDomain::Water=>Domain::Sea};
    if !domain_point_passable(seed,domain,V2::new(x,y)) {
        x=Fx::from_num(index % WORLD_SIZE as usize)+crate::fx!("0.5");
        y=Fx::from_num(index / WORLD_SIZE as usize)+crate::fx!("0.5");
    }
    out.push(ScatteredNode {
        pos: V2::new(x, y),
        res_type: rule.res_type,
        yield_: rule.yield_,
        regen: rule.regen,
    });
}

fn scatter_weighted(seed: u64, rules: &[ScatterRule]) -> Vec<ScatteredNode> {
    let n = WORLD_SIZE as usize;
    let grid = crate::worldgrid::world_grid(seed);
    let water = sailable_grid(seed);
    let sites: Vec<_> = (0..n * n)
        .map(|i| {
            node_site(
                seed,
                Fx::from_num(i % n) + crate::fx!("0.5"),
                Fx::from_num(i / n) + crate::fx!("0.5"),
            )
        })
        .collect();
    let mut covered = vec![false; n * n];
    let keep = KEEP_FOOTPRINT;
    for slot in 0..crate::MAX_PLAYERS {
        let pos = find_keep_site(seed, slot, keep);
        for tile in footprint_tiles(keep, pos.x, pos.y) {
            if tile.tx >= 0 && tile.ty >= 0 && tile.tx < WORLD_SIZE && tile.ty < WORLD_SIZE {
                covered[(tile.ty * WORLD_SIZE + tile.tx) as usize] = true;
            }
        }
    }
    let grove: Vec<_> = if rules.iter().any(|r| r.clustered && r.count > 0) {
        (0..n * n)
            .map(|i| {
                let x = Fx::from_num(i % n) + crate::fx!("0.5");
                let y = Fx::from_num(i / n) + crate::fx!("0.5");
                if fbm(
                    x * GROVE_SCALE,
                    y * GROVE_SCALE,
                    seed_base(seed) ^ 0x6701,
                    3,
                ) > GROVE_T
                {
                    GROVE_BOOST
                } else {
                    GROVE_CUT
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut out = Vec::new();
    let mut settlement = Vec::new();
    for (ri, rule) in rules.iter().enumerate() {
        if rule.count <= 0 {
            continue;
        }
        let roll_seed = mix_seed(seed as u32, ri as u32 + 1) as u64;
        let habitat = rule.res_type == ResourceType::Food && rule.domain == ScatterDomain::Land;
        let weights = sites
            .iter()
            .enumerate()
            .map(|(i, site)| {
                let (x, y) = (i % n, i / n);
                if x < 3 || y < 3 || x >= n - 3 || y >= n - 3 || covered[i] {
                    return 0;
                }
                let valid = match rule.domain {
                    ScatterDomain::Land => biome_passable(site.biome),
                    ScatterDomain::Water => water[i],
                };
                if !valid {
                    return 0;
                }
                let fitness = (rule.density)(site);
                if fitness <= Fx::ZERO {
                    return 0;
                }
                if habitat {
                    // The habitat mask already encodes relative density; weighting
                    // accepted pasture cells again would square that preference.
                    return u64::from(hash2(x as i32, y as i32, roll_seed) < fitness);
                }
                let fitness = if rule.clustered {
                    fitness * grove[i]
                } else {
                    fitness
                };
                fitness.max(Fx::ZERO).to_bits() as u64
            })
            .collect();
        let mut mass = ScatterMass::new(weights);
        let mut random = Rng::new(mix_seed(seed as u32, 1013u32.wrapping_mul(ri as u32 + 1)));
        let begin = out.len();
        while out.len() - begin < rule.count as usize && mass.total > 0 {
            let anchor = mass.pick(&mut random);
            let count = random.range_i32(rule.patch.0, rule.patch.1).max(1) as usize;
            scatter_emit(seed, anchor, rule, &mut mass, &mut random, &mut out);
            let (x, y) = ((anchor % n) as i32, (anchor / n) as i32);
            for _ in 1..count {
                if out.len() - begin >= rule.count as usize {
                    break;
                }
                let mut neighbors = [(0usize, 0u64); 24];
                let mut length = 0;
                let mut total = 0u128;
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx < 0 || ny < 0 || nx >= WORLD_SIZE || ny >= WORLD_SIZE {
                            continue;
                        }
                        let index = (ny * WORLD_SIZE + nx) as usize;
                        let weight = mass.weight[index];
                        if weight != 0 {
                            neighbors[length] = (index, weight);
                            length += 1;
                            total += u128::from(weight);
                        }
                    }
                }
                if total == 0 {
                    break;
                }
                let mut ticket = scatter_ticket(&mut random, total);
                let mut picked = None;
                for &(index, weight) in &neighbors[..length] {
                    if ticket < u128::from(weight) {
                        picked = Some(index);
                        break;
                    }
                    ticket -= u128::from(weight);
                }
                scatter_emit(seed, picked.unwrap(), rule, &mut mass, &mut random, &mut out);
            }
        }
        if rule.settle_on_flat_ground {
            settlement.push((begin..out.len(), ri));
        }
    }
    // Relocating herds cannot consume the RNG stream or anchors of another layer.
    for (range, ri) in settlement {
        let rule = &rules[ri];
        let roll_seed = mix_seed(seed as u32, ri as u32 + 1) as u64;
        let mut occupied: std::collections::BTreeSet<_> = out[range.clone()]
            .iter()
            .map(|node| {
                (
                    node.pos.x.floor().to_num::<i32>(),
                    node.pos.y.floor().to_num::<i32>(),
                )
            })
            .collect();
        for index in range {
            let origin = out[index].pos;
            let site = node_site(seed, origin.x, origin.y);
            let region = region_at(seed, origin.x, origin.y);
            let mut best = (site.slope, origin);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let pos = origin.add(V2::new(Fx::from_num(dx), Fx::from_num(dy)));
                    let (x, y) = (pos.x.floor().to_num::<i32>(), pos.y.floor().to_num::<i32>());
                    if x < 3 || y < 3 || x >= WORLD_SIZE - 3 || y >= WORLD_SIZE - 3 {
                        continue;
                    }
                    let cell = (y * WORLD_SIZE + x) as usize;
                    if !domain_point_passable(seed, Domain::Land, pos) || covered[cell]
                        || occupied.contains(&(x, y))
                        || grid.biome[cell] != site.biome
                        || region_at(seed, pos.x, pos.y) != region
                    {
                        continue;
                    }
                    let candidate = node_site(seed, pos.x, pos.y);
                    if hash2(x, y, roll_seed) >= (rule.density)(&candidate) {
                        continue;
                    }
                    if candidate.slope < best.0 {
                        best = (candidate.slope, pos);
                    }
                }
            }
            if best.1 != origin {
                occupied.remove(&(
                    origin.x.floor().to_num::<i32>(),
                    origin.y.floor().to_num::<i32>(),
                ));
                occupied.insert((
                    best.1.x.floor().to_num::<i32>(),
                    best.1.y.floor().to_num::<i32>(),
                ));
                out[index].pos = best.1;
            }
        }
    }
    out
}

/// Each resource layer has its own RNG stream, so allocating more nodes in one
/// layer does not move another. Legacy seeds retain probability rejection;
/// modern seeds allocate the budget among eligible cells by relative fitness.
pub fn scatter_nodes(seed: u64, rules: &[ScatterRule]) -> Vec<ScatteredNode> {
    if seed_generation(seed) > 0 {
        return scatter_weighted(seed, rules);
    }
    let mut out = Vec::new();
    let span = Fx::from_num(WORLD_SIZE - 6);
    let three = crate::fx!("3");
    let base = seed_base(seed);
    let local_patch_density = seed_generation(seed) > 0;
    for (ri, rule) in rules.iter().enumerate() {
        let ri = ri as u32;
        let mut rand = Rng::new(mix_seed(seed as u32, 1013u32.wrapping_mul(ri + 1)));
        let mut placed = 0;
        let mut attempts = 0;
        let budget = rule.count.max(60) * 80;
        let roll_seed = mix_seed(seed as u32, ri + 1) as u64;
        let on_surface = |x: Fx, y: Fx| match rule.domain {
            ScatterDomain::Land => is_land(seed, x, y),
            ScatterDomain::Water => {
                is_sailable(seed, x.floor().to_num::<i32>(), y.floor().to_num::<i32>())
            }
        };
        while placed < rule.count && attempts < budget {
            attempts += 1;
            let x = three + rand.next_fx() * span;
            let y = three + rand.next_fx() * span;
            if !on_surface(x, y) {
                continue;
            }
            let roll = hash2(
                x.floor().to_num::<i32>(),
                y.floor().to_num::<i32>(),
                roll_seed,
            );
            let mut density = (rule.density)(&node_site(seed, x, y));
            if rule.clustered {
                let gv = fbm(x * GROVE_SCALE, y * GROVE_SCALE, base ^ 0x6701, 3);
                density *= if gv > GROVE_T { GROVE_BOOST } else { GROVE_CUT };
            }
            if roll < density {
                let (pmin, pmax) = rule.patch;
                let want = if pmax > pmin {
                    pmin + (rand.next_fx() * Fx::from_num(pmax - pmin + 1))
                        .floor()
                        .to_num::<i32>()
                        .min(pmax - pmin)
                } else {
                    pmin
                };
                let (x, y) = if local_patch_density && rule.settle_on_flat_ground {
                    let origin = node_site(seed, x, y);
                    let region = region_at(seed, x, y);
                    let occupied = |px: Fx, py: Fx| {
                        out.iter().any(|n: &ScatteredNode| {
                            n.pos.x.floor() == px.floor() && n.pos.y.floor() == py.floor()
                        })
                    };
                    let mut best = (!occupied(x, y)).then_some((origin.slope, x, y));
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (px, py) = (x + Fx::from_num(dx), y + Fx::from_num(dy));
                            if !on_surface(px, py)
                                || region_at(seed, px, py) != region
                                || occupied(px, py)
                            {
                                continue;
                            }
                            let site = node_site(seed, px, py);
                            if site.biome != origin.biome
                                || hash2(
                                    px.floor().to_num::<i32>(),
                                    py.floor().to_num::<i32>(),
                                    roll_seed,
                                ) >= (rule.density)(&site)
                            {
                                continue;
                            }
                            if best.is_none_or(|(slope, _, _)| site.slope < slope) {
                                best = Some((site.slope, px, py));
                            }
                        }
                    }
                    let Some((_, px, py)) = best else { continue };
                    (px, py)
                } else {
                    (x, y)
                };
                // first node on the accepted tile, the rest packed around it
                out.push(ScatteredNode {
                    pos: V2::new(x, y),
                    res_type: rule.res_type,
                    yield_: rule.yield_,
                    regen: rule.regen,
                });
                placed += 1;
                let mut added = 1;
                let mut tries = 0;
                while added < want && placed < rule.count && tries < want * 6 {
                    tries += 1;
                    let ox = (rand.next_fx() - crate::fx!("0.5")) * crate::fx!("2.4");
                    let oy = (rand.next_fx() - crate::fx!("0.5")) * crate::fx!("2.4");
                    let (px, py) = (x + ox, y + oy);
                    if !on_surface(px, py) {
                        continue;
                    }
                    // one node per tile inside the patch
                    let (ptx, pty) = (px.floor().to_num::<i32>(), py.floor().to_num::<i32>());
                    let dup = out.iter().rev().take(want as usize).any(|n| {
                        n.pos.x.floor().to_num::<i32>() == ptx
                            && n.pos.y.floor().to_num::<i32>() == pty
                    });
                    if dup {
                        continue;
                    }
                    if local_patch_density
                        && hash2(ptx, pty, roll_seed) >= (rule.density)(&node_site(seed, px, py))
                    {
                        continue;
                    }
                    out.push(ScatteredNode {
                        pos: V2::new(px, py),
                        res_type: rule.res_type,
                        yield_: rule.yield_,
                        regen: rule.regen,
                    });
                    placed += 1;
                    added += 1;
                }
            }
        }
    }
    out
}

// ── fair starts ──────────────────────────────────────────────────────────────

pub const FAIR_RADIUS: Fx = crate::fx!("20");
pub const FAIR_MIN_WOOD: usize = 4;
pub const FAIR_MIN_STONE: usize = 2;
pub const FAIR_MIN_FOOD: usize = 2;

/// The map's biggest connected region — the "mainland".
pub fn dominant_region(seed: u64) -> u16 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static DOM: OnceLock<Mutex<HashMap<u64, u16>>> = OnceLock::new();
    let m = DOM.get_or_init(|| Mutex::new(HashMap::new()));
    let mut m = m.lock().unwrap();
    *m.entry(seed)
        .or_insert_with(|| largest_region(region_grid(seed)))
}

/// Every landmass a player may be seated on, biggest first (ties by region id).
///
/// On a mainland preset this is exactly `[dominant_region(seed)]` — the rule
/// that has always applied, expressed through the new one, which is why those
/// maps do not move a tile. Where the generator makes islands on purpose
/// (`MapBias::sea_starts`) it is every land region of at least
/// `START_REGION_MIN` tiles that touches the main water body: big enough to hold
/// a start's guaranteed resources, and connected to every other start by sea, so
/// a match on it can still be won.
pub fn start_regions(seed: u64) -> &'static [u16] {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    static SETS: OnceLock<Mutex<HashMap<u64, &'static [u16]>>> = OnceLock::new();
    let sets = SETS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut s = sets.lock().unwrap();
    if let Some(&v) = s.get(&seed) {
        return v;
    }
    let main = dominant_region(seed);
    let list: Vec<u16> = if !seed_bias(seed).sea_starts {
        vec![main]
    } else {
        let regions = region_grid(seed);
        let sizes = region_sizes(regions);
        let bodies = water_region_grid(seed);
        let ocean = main_water_body(seed);
        let mut on_the_sea = vec![false; sizes.len()];
        for ty in 0..WORLD_SIZE {
            for tx in 0..WORLD_SIZE {
                let r = regions[(ty * WORLD_SIZE + tx) as usize];
                if r == u16::MAX || on_the_sea[r as usize] {
                    continue;
                }
                on_the_sea[r as usize] = ADJ4.iter().any(|(dx, dy)| {
                    let (nx, ny) = (tx + dx, ty + dy);
                    nx >= 0
                        && ny >= 0
                        && nx < WORLD_SIZE
                        && ny < WORLD_SIZE
                        && bodies[(ny * WORLD_SIZE + nx) as usize] == ocean
                });
            }
        }
        let mut v: Vec<u16> = (0..sizes.len() as u16)
            .filter(|&r| {
                r == main || (sizes[r as usize] >= START_REGION_MIN && on_the_sea[r as usize])
            })
            .collect();
        v.sort_by_key(|&r| (std::cmp::Reverse(sizes[r as usize]), r));
        v
    };
    let leaked: &'static [u16] = Box::leak(list.into_boxed_slice());
    s.insert(seed, leaked);
    leaked
}

/// How many of the eight slots each qualifying island may take, proportional to
/// its area. Rounded UP, so the caps always cover all eight and a two-island map
/// never leaves a slot homeless.
fn start_quota(seed: u64) -> Vec<u32> {
    let regions = start_regions(seed);
    if regions.len() < 2 {
        return vec![crate::MAX_PLAYERS as u32];
    }
    let sizes = region_sizes(region_grid(seed));
    let total: u64 = regions.iter().map(|&r| sizes[r as usize] as u64).sum();
    let slots = crate::MAX_PLAYERS as u64;
    regions
        .iter()
        .map(|&r| {
            let t = sizes[r as usize] as u64;
            (slots * t).div_ceil(total.max(1)).max(1) as u32
        })
        .collect()
}

/// Nearest tile to `from` belonging to any region in `want`, by the same
/// deterministic ring scan the dominant-region snap has always used.
fn nearest_region_tile(seed: u64, from: V2, want: &dyn Fn(u16) -> bool) -> Option<V2> {
    let grid = region_grid(seed);
    let sx = from.x.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    let sy = from.y.to_num::<i32>().clamp(0, WORLD_SIZE - 1);
    let half = crate::fx!("0.5");
    for r in 0..WORLD_SIZE {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let (tx, ty) = (sx + dx, sy + dy);
                if tx < 3 || ty < 3 || tx >= WORLD_SIZE - 3 || ty >= WORLD_SIZE - 3 {
                    continue;
                }
                if want(grid[(ty * WORLD_SIZE + tx) as usize]) {
                    return Some(V2::new(Fx::from_num(tx) + half, Fx::from_num(ty) + half));
                }
            }
        }
    }
    None
}

fn town_candidates(seed: u64) -> Vec<(V2, u16, i64)> {
    let n = WORLD_SIZE as usize;
    let stride = n + 1;
    let world = crate::worldgrid::world_grid(seed);
    let regions = region_grid(seed);
    let mut prefix = vec![0i32; stride * stride];
    for y in 0..n {
        let mut row = 0;
        for x in 0..n {
            let i = y * n + x;
            row += i32::from(
                is_buildable_tile(seed, x as i32, y as i32)
                    && world.slope[i] <= BUILD_SLOPE_MAX,
            );
            prefix[(y + 1) * stride + x + 1] = prefix[y * stride + x + 1] + row;
        }
    }
    let area = |x: usize, y: usize, r: usize| {
        let (x0, y0, x1, y1) = (x - r, y - r, x + r + 1, y + r + 1);
        prefix[y1 * stride + x1] + prefix[y0 * stride + x0]
            - prefix[y0 * stride + x1]
            - prefix[y1 * stride + x0]
    };
    let mut sites = Vec::new();
    for y in (18..n - 18).step_by(2) {
        for x in (18..n - 18).step_by(2) {
            let i = y * n + x;
            if regions[i] == u16::MAX || area(x, y, 3) != 49 {
                continue;
            }
            let pos = V2::new(
                Fx::from_num(x) + crate::fx!("0.5"),
                Fx::from_num(y) + crate::fx!("0.5"),
            );
            let footprint =
                KEEP_FOOTPRINT;
            if footprint_relief(seed, footprint, pos.x, pos.y)
                > FOUNDATION_RELIEF
            {
                continue;
            }
            let room = area(x, y, 16) as i64;
            let soil = (world.fertility[i] * Fx::from_num(600)).to_num::<i64>();
            sites.push((pos, regions[i], room * 24 + soil));
        }
    }
    sites
}

/// All eight seats at once. Slots are filled in order, each taking the nearest
/// tile of any island that still has room, so the seating is a pure function of
/// the seed and reads the same on every client. Cached because `start_point` is
/// called per slot by the fair-start top-up and the keep siting.
fn start_seats(seed: u64) -> &'static [V2] {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    static SEATS: OnceLock<Mutex<HashMap<u64, &'static [V2]>>> = OnceLock::new();
    let seats = SEATS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut s = seats.lock().unwrap();
    if let Some(&v) = s.get(&seed) {
        return v;
    }
    let regions = start_regions(seed);
    let quota = start_quota(seed);
    let main = dominant_region(seed);
    let mut used = vec![0u32; regions.len()];
    let mut out: Vec<V2> = Vec::with_capacity(crate::MAX_PLAYERS);
    let towns = if seed_generation(seed) > 0 {
        town_candidates(seed)
    } else {
        Vec::new()
    };
    for slot in 0..crate::MAX_PLAYERS {
        let c = crate::content::spawn_corner(slot);
        let open = |r: u16| {
            regions
                .iter()
                .position(|&q| q == r)
                .is_some_and(|i| used[i] < quota[i])
        };
        let town = towns
            .iter()
            .filter(|(p, region, _)| {
                open(*region)
                    && out
                        .iter()
                        .all(|other| crate::math::dist2(*p, *other) >= crate::fx!("3600"))
            })
            .max_by_key(|(p, _, room)| {
                (
                    *room - (crate::math::dist2(*p, c) / crate::fx!("8")).to_num::<i64>(),
                    std::cmp::Reverse(p.y),
                    std::cmp::Reverse(p.x),
                )
            })
            .map(|(p, _, _)| *p);
        let p = town
            .or_else(|| nearest_region_tile(seed, c, &open))
            // every island full: fall back to the mainland, i.e. exactly the
            // rule this replaced, so the change adds no way to fail
            .or_else(|| nearest_region_tile(seed, c, &|r| r == main))
            .unwrap_or_else(|| find_land_near(seed, c.x, c.y));
        if let Some(i) = regions.iter().position(|&q| q == region_at(seed, p.x, p.y)) {
            used[i] += 1;
        }
        out.push(p);
    }
    let leaked: &'static [V2] = Box::leak(out.into_boxed_slice());
    s.insert(seed, leaked);
    leaked
}

/// Where slot `i` actually starts on this map: the spawn anchor snapped to the
/// nearest tile of a legal start island (`start_regions`). On a mainland preset
/// that is the dominant region and nothing else, so every player shares one
/// landmass; on an archipelago the eight seats spread over the islands the sea
/// connects, in proportion to how much land each one has.
pub fn start_point(seed: u64, slot: usize) -> V2 {
    start_seats(seed)[slot % crate::MAX_PLAYERS]
}

/// How far the keep scan looks before it loosens the flatness cap.
const KEEP_SCAN_R: i32 = 70;

/// A safe keep site near the slot's start: every footprint tile passable,
/// buildable, FLAT, on the START'S OWN island, with open ground around it
/// (peasants must reach the deposit edge from all sides — a keep wedged
/// against cliffs/water strands its economy). Of the candidates on the
/// nearest ring that qualifies, the FLATTEST wins, so a keep never ends up
/// perched on a crest just because the scan reached it first.
pub fn find_keep_site(seed: u64, slot: usize, footprint: i32) -> V2 {
    let start = start_point(seed, slot);
    // the start's OWN landmass, which on a mainland preset IS the dominant one
    let main = region_at(seed, start.x, start.y);
    let grid = region_grid(seed);
    let half = crate::fx!("0.5");
    let fp_lo = -(footprint / 2);
    let fp_hi = footprint / 2 + footprint % 2;
    let sx = start.x.to_num::<i32>();
    let sy = start.y.to_num::<i32>();
    let flatness = |cx: i32, cy: i32| -> (Fx, Fx) {
        let c = V2::new(Fx::from_num(cx) + half, Fx::from_num(cy) + half);
        let mut worst = Fx::ZERO;
        for dy in fp_lo..fp_hi {
            for dx in fp_lo..fp_hi {
                worst = worst.max(slope_at(
                    seed,
                    c.x + Fx::from_num(dx),
                    c.y + Fx::from_num(dy),
                ));
            }
        }
        (
            worst,
            footprint_relief(seed, footprint, c.x, c.y),
        )
    };
    let ok = |cx: i32, cy: i32| -> bool {
        // footprint entirely on the mainland
        for dy in fp_lo..fp_hi {
            for dx in fp_lo..fp_hi {
                let (tx, ty) = (cx + dx, cy + dy);
                if tx < 4 || ty < 4 || tx >= WORLD_SIZE - 4 || ty >= WORLD_SIZE - 4 {
                    return false;
                }
                if grid[(ty * WORLD_SIZE + tx) as usize] != main {
                    return false;
                }
                if !is_buildable_tile(seed, tx, ty) {
                    return false;
                }
            }
        }
        // open ground: most tiles within radius 4 walkable on the mainland
        let mut open = 0;
        for dy in -4..=4i32 {
            for dx in -4..=4i32 {
                let (tx, ty) = (cx + dx, cy + dy);
                if tx >= 0
                    && ty >= 0
                    && tx < WORLD_SIZE
                    && ty < WORLD_SIZE
                    && grid[(ty * WORLD_SIZE + tx) as usize] == main
                {
                    open += 1;
                }
            }
        }
        open >= 58 // ~72% of the 9x9 block
    };
    // two relaxation steps of the flatness cap, then the terrain-only rules
    // over the whole map — the fall-through must never be an unchecked tile
    let caps = [
        (
            BUILD_SLOPE_MAX,
            FOUNDATION_RELIEF,
            KEEP_SCAN_R,
        ),
        (
            BUILD_SLOPE_MAX * crate::fx!("1.7"),
            FOUNDATION_RELIEF * crate::fx!("1.7"),
            KEEP_SCAN_R,
        ),
        (Fx::MAX, Fx::MAX, WORLD_SIZE),
    ];
    for (slope_cap, relief_cap, max_r) in caps {
        for r in 0..max_r {
            let mut best: Option<(Fx, i32, i32)> = None;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    let (cx, cy) = (sx + dx, sy + dy);
                    if !ok(cx, cy) {
                        continue;
                    }
                    let (worst, relief) = flatness(cx, cy);
                    if worst > slope_cap || relief > relief_cap {
                        continue;
                    }
                    let score = worst + relief;
                    if best.is_none_or(|(b, _, _)| score < b) {
                        best = Some((score, cx, cy));
                    }
                }
            }
            if let Some((_, cx, cy)) = best {
                return V2::new(Fx::from_num(cx) + half, Fx::from_num(cy) + half);
            }
        }
    }
    start
}

/// Top up the scatter so EVERY spawn slot has the guaranteed minimum of wood /
/// stone / food within `FAIR_RADIUS` — placed deterministically on passable
/// tiles ringing the start, in the start's own connected region. Mirrored
/// fairness by construction: all slots get the same minima.
pub fn fair_start_nodes(
    seed: u64,
    existing: &[ScatteredNode],
    slots: usize,
    tree_yield: i32,
    stone_yield: i32,
    food_yield: i32,
) -> Vec<ScatteredNode> {
    let mut extra: Vec<ScatteredNode> = Vec::new();
    let r2 = FAIR_RADIUS * FAIR_RADIUS;
    let footprint = KEEP_FOOTPRINT;
    let keeps: Vec<_> = if seed_generation(seed) > 0 {
        (0..slots)
            .map(|slot| find_keep_site(seed, slot, footprint))
            .collect()
    } else {
        Vec::new()
    };
    let covered: std::collections::BTreeSet<_> = keeps
        .iter()
        .flat_map(|p| footprint_tiles(footprint, p.x, p.y))
        .map(|t| (t.tx, t.ty))
        .collect();
    let starts = (0..slots)
        .map(|slot| (slot, start_point(seed, slot)))
        .chain(keeps.iter().copied().enumerate());
    for (slot, start) in starts {
        let region = region_at(seed, start.x, start.y);
        let mut have = [0usize; 3]; // wood, stone, food
        let count = |nodes: &[ScatteredNode], have: &mut [usize; 3]| {
            for n in nodes {
                let dx = n.pos.x - start.x;
                let dy = n.pos.y - start.y;
                if dx * dx + dy * dy > r2
                    || covered.contains(&(n.pos.x.to_num::<i32>(), n.pos.y.to_num::<i32>()))
                {
                    continue;
                }
                // A grove on the far side of a cliff is not a grove this start
                // HAS. Counting it satisfied the guarantee without topping up,
                // and the top-up is the only thing that places in-region: seed
                // 48514 slot 1 had seven trees inside the radius and NOT ONE it
                // could walk to, so that base never gathered a stick of wood
                // for the whole match.
                if region_at(seed, n.pos.x, n.pos.y) != region {
                    continue;
                }
                match n.res_type {
                    ResourceType::Wood => have[0] += 1,
                    ResourceType::Stone => have[1] += 1,
                    ResourceType::Food => have[2] += 1,
                    ResourceType::Gold => {}
                }
            }
        };
        count(existing, &mut have);
        count(&extra, &mut have);

        let wants = [
            (
                FAIR_MIN_WOOD.saturating_sub(have[0]),
                ResourceType::Wood,
                tree_yield,
            ),
            (
                FAIR_MIN_STONE.saturating_sub(have[1]),
                ResourceType::Stone,
                stone_yield,
            ),
            (
                FAIR_MIN_FOOD.saturating_sub(have[2]),
                ResourceType::Food,
                food_yield,
            ),
        ];
        for (missing, res_type, yield_) in wants {
            let mut left = missing;
            if left == 0 {
                continue;
            }
            // AoE-style ring bands: each resource class starts its scan at
            // its own distance (food close, wood mid, stone farther), so a
            // start never spawns with everything piled at one distance; the
            // scan widens toward FAIR_RADIUS when the near rings come up dry
            let band_lo = match res_type {
                ResourceType::Food => 3,
                ResourceType::Wood => 4,
                ResourceType::Stone => 6,
                ResourceType::Gold => 8,
            };
            let sx = start.x.to_num::<i32>();
            let sy = start.y.to_num::<i32>();
            // Guaranteed stone goes on ground stone could have come from while
            // any is in reach — otherwise the one deposit every start is owed
            // is also the one deposit sitting in the middle of a meadow. The
            // unfiltered second pass is what keeps the guarantee absolute.
            for pass in 0..2 {
                if left == 0 {
                    break;
                }
                let rocky_only = pass == 0 && res_type == ResourceType::Stone;
                'ring: for r in band_lo..(FAIR_RADIUS.to_num::<i32>()) {
                    // walk the ring perimeter starting at a per-(slot, resource)
                    // hashed corner so different kinds land on different sides
                    let perimeter: Vec<(i32, i32)> = {
                        let mut cells = Vec::with_capacity((8 * r) as usize);
                        for dx in -r..=r {
                            cells.push((dx, -r));
                        }
                        for dy in (-r + 1)..=r {
                            cells.push((r, dy));
                        }
                        for dx in (-r..r).rev() {
                            cells.push((dx, r));
                        }
                        for dy in ((-r + 1)..r).rev() {
                            cells.push((-r, dy));
                        }
                        let spin = (hash2(slot as i32 * 31 + 7, res_type as i32 * 17 + 3, seed)
                            * Fx::from_num(cells.len() as i32))
                        .to_num::<usize>()
                            % cells.len().max(1);
                        cells.rotate_left(spin);
                        cells
                    };
                    for (dx, dy) in perimeter {
                        {
                            let (tx, ty) = (sx + dx, sy + dy);
                            if tx < 3 || ty < 3 || tx >= WORLD_SIZE - 3 || ty >= WORLD_SIZE - 3 {
                                continue;
                            }
                            // the rings are square, the guarantee is a circle:
                            // a corner tile of ring 18 is 25 tiles out and does
                            // not count towards the minimum it was placed for
                            let (fdx, fdy) = (Fx::from_num(dx), Fx::from_num(dy));
                            if fdx * fdx + fdy * fdy > r2 {
                                continue;
                            }
                            if !is_passable(seed, tx, ty) || covered.contains(&(tx, ty)) {
                                continue;
                            }
                            let p = V2::new(
                                Fx::from_num(tx) + crate::fx!("0.5"),
                                Fx::from_num(ty) + crate::fx!("0.5"),
                            );
                            if region_at(seed, p.x, p.y) != region {
                                continue;
                            }
                            if rocky_only
                                && slope_at(seed, p.x, p.y) < crate::content::SCREE_T
                                && crate::biomes::rock_density(sample_terrain(seed, p.x, p.y).biome)
                                    == Fx::ZERO
                            {
                                continue;
                            }
                            // thin out: accept ~1 tile in 3, hashed per kind
                            if hash2(tx, ty, mix_seed(seed as u32, res_type as u32 + 77) as u64)
                                > crate::fx!("0.34")
                            {
                                continue;
                            }
                            // keep clear of already-placed nodes on the same tile
                            let occupied = existing.iter().chain(extra.iter()).any(|n| {
                                n.pos.x.to_num::<i32>() == tx && n.pos.y.to_num::<i32>() == ty
                            });
                            if occupied {
                                continue;
                            }
                            extra.push(ScatteredNode {
                                pos: p,
                                res_type,
                                yield_,
                                regen: 0,
                            });
                            left -= 1;
                            if left == 0 {
                                break 'ring;
                            }
                        }
                    }
                }
            }
        }
    }
    extra
}

/// Nearest buildable land near (x, y), via deterministic integer ring scan.
pub fn find_land_near(seed: u64, x: Fx, y: Fx) -> V2 {
    if is_land(seed, x, y) {
        return V2::new(x, y);
    }
    let lo = Fx::from_num(3);
    let hi = Fx::from_num(WORLD_SIZE - 3);
    for r in 1..WORLD_SIZE {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let nx = (x + Fx::from_num(dx)).clamp(lo, hi);
                let ny = (y + Fx::from_num(dy)).clamp(lo, hi);
                if is_land(seed, nx, ny) {
                    return V2::new(nx, ny);
                }
            }
        }
    }
    let c = Fx::from_num(WORLD_SIZE) / Fx::from_num(2);
    V2::new(c, c)
}

#[cfg(test)]
mod tests {
    #[test]
    fn shallow_marine_water_remains_sailable_under_the_canonical_surface() {
        use super::*;
        let seed = (compose_seed(1, 1) & u32::MAX as u64) | (5u64 << 32);
        let grid = crate::worldgrid::world_grid(seed);
        let surface = grid.surface().unwrap();
        let mut shallow = 0;
        for (i, biome) in grid.biome.iter().enumerate() {
            if !matches!(biome, Biome::DeepWater | Biome::ShallowWater) { continue; }
            let (x, y) = ((i % WORLD_SIZE as usize) as i32, (i / WORLD_SIZE as usize) as i32);
            let point = V2::new(Fx::from_num(x) + crate::fx!("0.5"), Fx::from_num(y) + crate::fx!("0.5"));
            let depth = surface.sample(point).depth();
            if depth <= Fx::ZERO || depth >= crate::fx!("0.3") { continue; }
            assert!(is_sailable(seed, x, y), "marine shoal at {point:?}, depth {depth}");
            assert!(domain_point_passable(seed, Domain::Sea, point));
            assert!(domain_segment_clear(seed, Domain::Sea, point, point));
            assert_ne!(water_region_at(seed, point.x, point.y), u16::MAX);
            shallow += 1;
        }
        assert!(shallow > 100, "the fixture did not exercise a marine shelf");
    }

    use super::*;

    #[test]
    fn terrain_is_reproducible() {
        let a = sample_terrain(7, crate::fx!("40.5"), crate::fx!("60.25"));
        let b = sample_terrain(7, crate::fx!("40.5"), crate::fx!("60.25"));
        assert_eq!(a.height, b.height);
        assert_eq!(a.biome, b.biome);
    }

    #[test]
    fn map_has_land_and_water() {
        let mut land = 0;
        let mut water = 0;
        let mut y = 4;
        while y < WORLD_SIZE - 4 {
            let mut x = 4;
            while x < WORLD_SIZE - 4 {
                if is_passable(11, x, y) {
                    land += 1
                } else {
                    water += 1
                }
                x += 4;
            }
            y += 4;
        }
        assert!(
            land > 0 && water > 0,
            "expected mixed land/water, got {land}/{water}"
        );
    }

    #[test]
    fn scatter_is_deterministic_and_reachable() {
        let rules = [ScatterRule {
            res_type: ResourceType::Wood,
            count: 50,
            yield_: 120,
            density: |s| crate::biomes::tree_density(s.biome),
            domain: ScatterDomain::Land,
            regen: 0,
            clustered: true,
            settle_on_flat_ground: false,
            patch: (1, 1),
        }];
        let a = scatter_nodes(3, &rules);
        let b = scatter_nodes(3, &rules);
        assert_eq!(a.len(), b.len());
        for (na, nb) in a.iter().zip(b.iter()) {
            assert_eq!(na.pos, nb.pos);
        }
        // every placed node sits on land
        for n in &a {
            assert!(is_land(3, n.pos.x, n.pos.y));
        }
    }
}

#[cfg(test)]
mod scatter_mass_tests {
    use super::*;

    #[test]
    fn maximum_fixed_point_fitness_fits_for_every_world_cell() {
        let count = (WORLD_SIZE * WORLD_SIZE) as usize;
        let fitness = Fx::MAX.to_bits() as u64;
        let mut mass = ScatterMass::new(vec![fitness; count]);
        assert!(mass.total > u128::from(u64::MAX));
        assert_eq!(mass.index(mass.total - 1), count - 1);
        let mut random = Rng::new(91);
        let picked = mass.pick(&mut random);
        assert!(picked < count);
        mass.remove(picked);
        assert_eq!(mass.total, (count as u128 - 1) * u128::from(fitness));
        assert_eq!(mass.weight[picked], 0);
    }

    #[test]
    fn each_integer_ticket_selects_exactly_its_weight_and_removed_cells_never_return() {
        let mut mass = ScatterMass::new(vec![0, 4, 0, 1, 9]);
        let counts = |mass: &ScatterMass| {
            let mut count = vec![0; mass.weight.len()];
            for ticket in 0..mass.total {
                count[mass.index(ticket)] += 1;
            }
            count
        };
        assert_eq!(counts(&mass), [0, 4, 0, 1, 9]);
        mass.remove(3);
        assert_eq!(counts(&mass), [0, 4, 0, 0, 9]);
        mass.remove(4);
        assert_eq!(counts(&mass), [0, 4, 0, 0, 0]);
        mass.remove(1);
        assert_eq!(mass.total, 0);
    }
}
