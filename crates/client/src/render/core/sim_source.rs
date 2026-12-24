//! Everything the renderer knows about the land comes through `read_world`. A
//! new world generator only has to fill `WorldFields`.

use bevy::prelude::*;
use saladin_sim::channels::ChannelField;
use saladin_sim::worldgrid::{WorldGrid, tile_index, world_grid};
use saladin_sim::terrain::{compose_seed, sample_terrain, seed_base, seed_bias, surface_height};
use saladin_sim::{Biome, Fx, GameMap, V2, WORLD_SIZE, hash2};

pub use super::ground_kind::GroundKind;
use super::composition;
use super::streams::Stream;

/// Edge of the playable square.
pub const PLAY: usize = WORLD_SIZE as usize;
/// Tiles of country drawn beyond each border.
pub const APRON: usize = 32;
pub const TILES: usize = PLAY + 2 * APRON;
/// Half-tile lattice, one more sample than cells.
pub const LATTICE: usize = TILES * 2 + 1;

#[derive(Clone, Copy, Debug, Default)]
pub struct Site {
    pub moisture: f32,
    /// 0 is the coldest country, 1 the hottest.
    pub fertility: f32,
    /// World-space drop across one tile.
    pub slope: f32,
    pub ore: f32,
}

#[derive(Clone, Debug)]
pub struct Road {
    /// World positions from end to end.
    pub points: Vec<Vec2>,
    /// Tiles from edge to edge.
    pub width: f32,
}

/// One world in plain floats, row-major with x fastest. Every grid covers the
/// playable square and its apron, so sample zero lies at world -`APRON`.
#[derive(Clone)]
pub struct WorldFields {
    /// Digest of the map this was read from.
    pub digest: u64,
    /// `LATTICE`^2 heights of dry land and of the bed under water.
    pub ground: Vec<f32>,
    /// `LATTICE`^2 water surface heights, meaningful where `shore` is negative.
    pub water: Vec<f32>,
    /// `LATTICE`^2, negative in water. Its zero contour is the shoreline;
    /// magnitudes away from it are not distances.
    pub shore: Vec<f32>,
    /// `LATTICE`^2, the same without the streams, whose lines are finer than
    /// the lattice.
    pub banks: Vec<f32>,
    pub streams: Vec<Stream>,
    /// `LATTICE`^2 current in tiles per second. Still where the water is sea.
    pub flow: Vec<Vec2>,
    /// `(LATTICE - 1)`^2: whether a cell splits from its low corner to its high
    /// corner rather than across.
    pub split: Vec<bool>,
    /// `TILES`^2.
    pub kind: Vec<GroundKind>,
    /// `LATTICE`^2 share of the ground lying under snow.
    pub snow: Vec<f32>,
    /// Height snow starts at, if the world has any.
    pub snow_line: Option<f32>,
    /// `TILES`^2.
    pub site: Vec<Site>,
    pub roads: Vec<Road>,
    /// Where each player's keep is founded.
    pub seats: Vec<Vec2>,
    pub climate: &'static str,
    /// Unit direction the wind blows toward.
    pub wind: Vec2,
    /// Stable per-world number for choices that only affect the picture.
    pub identity: u64,
}

/// World coordinate of a lattice sample.
pub fn lattice_at(index: usize) -> f32 {
    index as f32 * 0.5 - APRON as f32
}

/// Height and steepness of a tile, read at its centre.
fn lie(ground: &[f32], tile: usize) -> (f32, f32) {
    let i = (tile / TILES * 2 + 1) * LATTICE + tile % TILES * 2 + 1;
    let slope = Vec2::new(ground[i + 1] - ground[i - 1], ground[i + LATTICE] - ground[i - LATTICE]);
    (ground[i], slope.length())
}

/// Gathers the generator's stands into broad country and lays the snow.
pub fn dress(kind: &[GroundKind], water: &[GroundKind], ground: &[f32], seats: &[Vec2], salt: u32) -> Dressed {
    let heights: Vec<f32> = (0..TILES * TILES).map(|i| lie(ground, i).0).collect();
    let snow_line = composition::snow_line(kind, &heights);
    let bare: Vec<GroundKind> =
        kind.iter().enumerate().map(|(i, kind)| composition::without_snow(*kind, lie(ground, i).1)).collect();
    let snow = match snow_line {
        None => vec![0.0; LATTICE * LATTICE],
        Some(line) => (0..LATTICE * LATTICE)
            .map(|i| {
                let (x, z) = (i % LATTICE, i / LATTICE);
                let hold = |v: usize, d: isize| (v as isize + d).clamp(0, LATTICE as isize - 1) as usize;
                let at = |dx: isize, dz: isize| ground[hold(z, dz) * LATTICE + hold(x, dx)];
                // Every light of the day stands to the left of the default
                // view, toward low x and high z.
                let shaded = ((at(2, 0) - at(-2, 0)) * -1.0 + (at(0, 2) - at(0, -2))) * 0.35;
                composition::snow_at(ground[i], line, shaded.clamp(-1.0, 1.0), Vec2::new(lattice_at(x), lattice_at(z)), salt ^ 0x5e0)
            })
            .collect(),
    };
    Dressed { kind: composition::compose(&bare, water, seats, salt), snow, snow_line }
}

pub struct Dressed {
    pub kind: Vec<GroundKind>,
    pub snow: Vec<f32>,
    pub snow_line: Option<f32>,
}

/// Splits each cell along the diagonal its heights bend least across, which
/// keeps ridges and gullies in one piece.
pub fn natural_split(ground: &[f32]) -> Vec<bool> {
    let n = LATTICE;
    (0..(n - 1) * (n - 1))
        .map(|i| {
            let a = i / (n - 1) * n + i % (n - 1);
            (ground[a] - ground[a + n + 1]).abs() <= (ground[a + 1] - ground[a + n]).abs()
        })
        .collect()
}

/// Stands of a few tiles that share one draw, with wandering borders.
fn stand(x: usize, z: usize, seed: u64) -> f32 {
    const SPAN: f32 = 9.0;
    let noise = |salt: u64| hash2(x as i32 / 5, z as i32 / 5, seed ^ salt).to_num::<f32>() - 0.5;
    let p = Vec2::new(x as f32 + noise(0x51) * 5.0, z as f32 + noise(0x52) * 5.0) / SPAN;
    let cell = p.floor();
    let mut nearest = (f32::MAX, 0.0);
    for dz in -1..=1 {
        for dx in -1..=1 {
            let c = cell + Vec2::new(dx as f32, dz as f32);
            let at = |salt: u64| hash2(c.x as i32, c.y as i32, seed ^ salt).to_num::<f32>();
            let distance = (c + Vec2::new(at(0x61), at(0x62)) - p).length_squared();
            if distance < nearest.0 {
                nearest = (distance, at(0x63));
            }
        }
    }
    nearest.1
}

/// The stands a biome label breaks into.
fn kind_of(biome: Biome, moisture: f32, draw: f32) -> GroundKind {
    use GroundKind::*;
    let pick = |kinds: &[GroundKind]| kinds[((draw * kinds.len() as f32) as usize).min(kinds.len() - 1)];
    let wet = moisture > 0.42;
    match biome {
        Biome::DeepWater | Biome::ShallowWater => Seabed,
        Biome::River | Biome::Lake => Riverbed,
        Biome::Ford => Ford,
        Biome::Sand => Beach,
        Biome::Dunes => pick(&[Dune, Dune, Sand]),
        Biome::Desert => pick(&[Sand, Clay, Gravel, Sand]),
        Biome::Hammada => pick(&[Hammada, Gravel, Hammada, Clay]),
        Biome::SaltFlat => SaltFlat,
        Biome::Wadi => Wadi,
        Biome::Oasis => pick(&[PalmGrove, Garden]),
        Biome::Marsh => pick(&[Marsh, Reeds, Meadow]),
        Biome::Grassland if wet => pick(&[Meadow, Pasture, Meadow, Garden, OakWood, Wheat, Meadow]),
        Biome::Grassland => pick(&[Pasture, Wheat, Stubble, Meadow, Orchard, Fallow, Pasture]),
        Biome::Steppe => pick(&[Steppe, DryGrass, Steppe, Garigue, Stubble, Fallow]),
        Biome::Savanna => pick(&[DryGrass, Steppe, Garigue, Pasture]),
        Biome::Scrub => pick(&[Maquis, Garigue, Garigue, DryGrass, Maquis]),
        Biome::OliveGrove => pick(&[Orchard, Orchard, Vineyard, Garigue]),
        Biome::Forest => pick(&[OakWood, OakWood, OakWood, Meadow, Maquis]),
        Biome::Pine => pick(&[PineWood, CedarWood, PineWood, Alpine]),
        Biome::Hills => pick(&[Pasture, Garigue, Maquis, Steppe, OakWood]),
        Biome::Alpine => pick(&[Alpine, Scree, Alpine, Pasture]),
        Biome::Mountain => pick(&[Rock, Scree, Alpine]),
        Biome::Cliff => Cliff,
        Biome::Snow => Snow,
    }
}

const SEA: Fx = saladin_sim::fx!("0.38");

struct Old<'a> {
    seed: u64,
    grid: &'a WorldGrid,
    channels: Option<&'a ChannelField>,
}

/// Ground, water surface and the signed side of the shore at a point inside
/// the playable square.
struct Sounding {
    ground: f32,
    water: f32,
    shore: f32,
}

impl Old<'_> {
    fn is_sea(&self, tile: usize) -> bool {
        matches!(self.grid.biome[tile], Biome::DeepWater | Biome::ShallowWater)
    }

    fn sound(&self, point: V2) -> Sounding {
        if let Some(surface) = self.grid.surface() {
            let sample = surface.sample(point);
            let (ground, water) = (sample.ground.to_num::<f32>(), surface.water_level(point).to_num::<f32>());
            let below = ground - water;
            return Sounding { ground, water, shore: if sample.water.is_some() { below } else { below.max(1e-3) } };
        }
        let gain = seed_bias(self.seed).elev_gain;
        let raw = sample_terrain(self.seed, point.x, point.y).height;
        let Some(channels) = self.channels else {
            let height = surface_height(raw, gain).to_num::<f32>();
            let level = surface_height(SEA + seed_bias(self.seed).sea_shift, gain).to_num::<f32>();
            let half = saladin_sim::fx!("0.5");
            let wet = [(-half, -half), (half, -half), (-half, half), (half, half)]
                .into_iter()
                .filter(|(dx, dy)| {
                    let at = |v: Fx| v.clamp(Fx::ZERO, Fx::from_num(WORLD_SIZE - 1));
                    saladin_sim::biomes::biome_is_water(self.grid.biome[tile_index(at(point.x + dx), at(point.y + dy))])
                })
                .count() as f32;
            let shore = 1.0 - wet * 0.5;
            let ground = if shore < 0.0 { level.min(height) - 0.8 } else { height };
            return Sounding { ground, water: level, shore };
        };
        let shore = channels.water_at(point).to_num::<f32>();
        let level = surface_height(channels.water_height(point), gain).to_num::<f32>();
        if shore > 0.0 {
            return Sounding { ground: surface_height(raw, gain).to_num(), water: level, shore };
        }
        let measured = channels.sample(&channels.depth, point).to_num::<f32>();
        let depth = if self.is_sea(tile_index(point.x, point.y)) {
            measured.max((-shore * 0.30).clamp(0.0, 20.0))
        } else {
            measured * (-shore / 0.4).clamp(0.0, 1.0)
        };
        Sounding { ground: level - depth, water: level, shore }
    }
}

const ROAD_WIDTH: f32 = 1.0;

/// A place of the simulation's on the drawn plane.
pub fn flat(at: V2) -> Vec2 {
    Vec2::new(at.x.to_num(), at.y.to_num())
}

pub fn read_world(map: &GameMap) -> WorldFields {
    let spec = map.spec();
    let seed = compose_seed(spec.seed, spec.theatre as u8);
    let grid = world_grid(seed);
    let old = Old { seed, grid, channels: grid.channels() };
    let count = LATTICE * LATTICE;
    let edge = Fx::from_num(PLAY);
    let mut ground = Vec::with_capacity(count);
    let mut water = Vec::with_capacity(count);
    let mut shore = Vec::with_capacity(count);
    let mut flow = Vec::with_capacity(count);
    for iz in 0..LATTICE {
        for ix in 0..LATTICE {
            let at = Vec2::new(lattice_at(ix), lattice_at(iz));
            let point = V2::new(
                Fx::from_num(at.x).clamp(Fx::ZERO, edge),
                Fx::from_num(at.y).clamp(Fx::ZERO, edge),
            );
            let mut sounding = old.sound(point);
            // This generator ends at the border. Its sea floor sinks on beyond.
            let beyond = at.distance(at.clamp(Vec2::ZERO, Vec2::splat(PLAY as f32)));
            if sounding.shore < 0.0 {
                sounding.ground -= (beyond * 0.25).min(8.0);
            }
            ground.push(sounding.ground);
            water.push(sounding.water);
            shore.push(sounding.shore);
            let still = beyond > 0.0 || old.is_sea(tile_index(point.x.min(edge - Fx::ONE), point.y.min(edge - Fx::ONE)));
            flow.push(match old.channels {
                Some(channels) if !still => Vec2::new(
                    channels.sample(&channels.flow_x, point).to_num(),
                    channels.sample(&channels.flow_y, point).to_num(),
                ),
                _ => Vec2::ZERO,
            });
        }
    }
    let base = seed_base(seed);
    let inside = |v: usize| v.saturating_sub(APRON).min(PLAY - 1);
    let tiles = (0..TILES * TILES).map(|i| (i % TILES, i / TILES));
    let index = |(x, z): (usize, usize)| inside(z) * PLAY + inside(x);
    let stands: Vec<GroundKind> = tiles
        .clone()
        .map(|(x, z)| {
            let i = index((x, z));
            kind_of(grid.biome[i], grid.moisture[i].to_num(), stand(x, z, base))
        })
        .collect();
    let seats: Vec<Vec2> = map.seats().iter().map(|seat| flat(seat.keep.centre())).collect();
    let Dressed { kind, snow, snow_line } = dress(&stands, &stands, &ground, &seats, base as u32);
    WorldFields {
        digest: map.digest(),
        split: natural_split(&ground),
        ground,
        water,
        banks: shore.clone(),
        streams: Vec::new(),
        shore,
        flow,
        kind,
        snow,
        snow_line,
        site: tiles
            .map(|tile| {
                let i = index(tile);
                Site {
                    moisture: grid.moisture[i].to_num(),
                    fertility: grid.fertility[i].to_num(),
                    slope: grid.slope[i].to_num(),
                    ore: grid.ore[i].to_num(),
                }
            })
            .collect(),
        roads: map
            .plan()
            .roads
            .iter()
            .map(|line| Road { points: line.iter().map(|t| flat(t.centre())).collect(), width: ROAD_WIDTH })
            .collect(),
        seats,
        climate: grid.climate.id,
        wind: Vec2::new(grid.wind.0 as f32, grid.wind.1 as f32).try_normalize().unwrap_or(Vec2::X),
        identity: base,
    }
}

#[cfg(test)]
pub fn laid(seed: u64, theatre: u8) -> GameMap {
    let theatre = saladin_sim::Theatre::from_u8(theatre).unwrap();
    GameMap::generate(saladin_sim::MapSpec { seed, theatre, players: 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_biome_breaks_into_stands_of_its_own_country() {
        for draw in [0.0, 0.3, 0.6, 0.99, 1.0] {
            assert_eq!(kind_of(Biome::Snow, 0.5, draw), GroundKind::Snow);
            assert_ne!(kind_of(Biome::Forest, 0.5, draw), GroundKind::Sand);
        }
        let grass: std::collections::HashSet<_> =
            (0..20).map(|i| kind_of(Biome::Grassland, 0.6, i as f32 / 20.0)).collect();
        assert!(grass.len() >= 4, "a meadow is not one green: {grass:?}");
    }

    #[test]
    fn stands_hold_together_over_several_tiles() {
        let same = (0..2000)
            .filter(|i| {
                let (x, z) = (i % 50 + 100, i / 50 + 100);
                stand(x, z, 11) == stand(x + 1, z, 11)
            })
            .count();
        assert!((1200..1950).contains(&same), "{same} of 2000 neighbours agree");
    }

    #[test]
    fn a_cell_splits_along_its_gentler_diagonal() {
        let mut ground = vec![0.0; LATTICE * LATTICE];
        ground[0] = 1.0;
        ground[LATTICE + 1] = 1.0;
        assert!(natural_split(&ground)[0], "the ridge joins the two raised corners");
        ground[LATTICE + 1] = 0.0;
        assert!(!natural_split(&ground)[0]);
    }

    #[test]
    fn the_land_goes_on_past_the_border() {
        let fields = read_world(&laid(11, 1));
        assert_eq!(fields.ground.len(), LATTICE * LATTICE);
        assert_eq!(fields.kind.len(), TILES * TILES);
        let step = fields
            .ground
            .chunks(LATTICE)
            .map(|row| (row[APRON * 2] - row[APRON * 2 - 1]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.6, "the ground jumps {step} at the border");
    }
}
