//! Everything the baked world maps know about the simulation comes through
//! `read_world`. A new world generator only has to fill `WorldFields`.

use bevy::prelude::*;
use saladin_sim::{Biome, Fx, V2, WORLD_SIZE, seed_base, worldgrid::world_grid};

use crate::terrain;

pub const TILES: usize = WORLD_SIZE as usize;
/// Half-tile lattice, one more sample than cells.
pub const LATTICE: usize = TILES * 2 + 1;

/// How much of each ground cover a tile wears. Shares sum to one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cover {
    pub lush: f32,
    pub dry: f32,
    pub soil: f32,
    pub sand: f32,
    pub gravel: f32,
    pub mud: f32,
    pub salt: f32,
    pub snow: f32,
}

impl Cover {
    pub fn to_array(self) -> [f32; 8] {
        [self.lush, self.dry, self.soil, self.sand, self.gravel, self.mud, self.salt, self.snow]
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Site {
    pub moisture: f32,
    pub fertility: f32,
    /// World-space drop across one tile.
    pub slope: f32,
    pub ore: f32,
}

/// One world in plain floats, row-major with x fastest.
pub struct WorldFields {
    /// `LATTICE`^2 heights of dry land and of the bed under water.
    pub ground: Vec<f32>,
    /// `LATTICE`^2 water surface heights, meaningful where `shore` is negative.
    pub water: Vec<f32>,
    /// `LATTICE`^2, negative in water. Its zero contour is the shoreline;
    /// magnitudes away from it are not distances.
    pub shore: Vec<f32>,
    /// `LATTICE`^2 current in tiles per second.
    pub flow: Vec<Vec2>,
    /// `TILES`^2.
    pub cover: Vec<Cover>,
    /// `TILES`^2.
    pub site: Vec<Site>,
    pub climate: &'static str,
    /// Unit direction the wind blows toward.
    pub wind: Vec2,
    /// Stable per-world number for choices that only affect the picture.
    pub identity: u64,
}

fn cover_of(biome: Biome, moisture: f32) -> Cover {
    let c = Cover::default();
    let cover = match biome {
        Biome::DeepWater => Cover { sand: 1.0, ..c },
        Biome::ShallowWater => Cover { sand: 0.8, gravel: 0.2, ..c },
        Biome::Sand | Biome::Dunes => Cover { sand: 1.0, ..c },
        Biome::Desert => Cover { sand: 0.6, gravel: 0.25, dry: 0.15, ..c },
        Biome::Steppe => Cover { dry: 0.75, soil: 0.25, ..c },
        Biome::Grassland => Cover { lush: 0.75, dry: 0.25, ..c },
        Biome::Forest => Cover { lush: 0.6, soil: 0.4, ..c },
        Biome::Hills => Cover { dry: 0.4, lush: 0.35, soil: 0.25, ..c },
        Biome::Mountain => Cover { gravel: 0.6, dry: 0.2, soil: 0.2, ..c },
        Biome::Snow => Cover { snow: 1.0, ..c },
        Biome::Oasis => Cover { lush: 0.85, mud: 0.15, ..c },
        Biome::River => Cover { gravel: 0.5, mud: 0.5, ..c },
        Biome::Ford => Cover { gravel: 0.8, mud: 0.2, ..c },
        Biome::Cliff => Cover { gravel: 0.7, soil: 0.3, ..c },
        Biome::Lake => Cover { mud: 0.7, sand: 0.3, ..c },
        Biome::Marsh => Cover { mud: 0.55, lush: 0.45, ..c },
        Biome::Wadi => Cover { gravel: 0.6, sand: 0.4, ..c },
        Biome::SaltFlat => Cover { salt: 1.0, ..c },
        Biome::Hammada => Cover { gravel: 0.8, sand: 0.2, ..c },
        Biome::Savanna => Cover { dry: 0.8, lush: 0.1, soil: 0.1, ..c },
        Biome::Scrub => Cover { dry: 0.5, soil: 0.35, lush: 0.15, ..c },
        Biome::Pine => Cover { soil: 0.5, lush: 0.5, ..c },
        Biome::OliveGrove => Cover { soil: 0.55, dry: 0.3, lush: 0.15, ..c },
        Biome::Alpine => Cover { lush: 0.45, gravel: 0.4, dry: 0.15, ..c },
    };
    // Rain moves the lush share within a label, so a biome is never one tone.
    let turf = cover.lush + cover.dry;
    let rain = smoothstep(0.18, 0.62, moisture);
    let lush = cover.lush * 0.5 + turf * rain * 0.5;
    Cover { lush, dry: turf - lush, ..cover }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn read_world(seed: u64) -> WorldFields {
    let grid = world_grid(seed);
    let field = terrain::build_height_field(seed);
    let channels = grid.channels();
    let count = LATTICE * LATTICE;
    let mut ground = Vec::with_capacity(count);
    let mut water = Vec::with_capacity(count);
    let mut shore = Vec::with_capacity(count);
    let mut flow = Vec::with_capacity(count);
    let half = saladin_sim::fx!("0.5");
    let is_wet = |tile: usize| saladin_sim::biomes::biome_is_water(grid.biome[tile]);
    for iz in 0..LATTICE {
        for ix in 0..LATTICE {
            let (x, z) = (ix as f32 * 0.5, iz as f32 * 0.5);
            let point = V2::new(Fx::from_num(ix) * half, Fx::from_num(iz) * half);
            let bed = terrain::bed_height_at(&field, x, z);
            ground.push(bed);
            if let Some(surface) = grid.surface() {
                let sample = surface.sample(point);
                let level = surface.water_level(point).to_num::<f32>();
                water.push(level);
                shore.push(if sample.water.is_some() { bed - level } else { (bed - level).max(1e-3) });
            } else {
                water.push(terrain::height_at(&field, x, z));
                shore.push(channels.map_or_else(
                    || {
                        let around = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| {
                            let tx = ((ix + dx).saturating_sub(1) / 2).min(TILES - 1);
                            let tz = ((iz + dz).saturating_sub(1) / 2).min(TILES - 1);
                            if is_wet(tz * TILES + tx) { -1.0 } else { 1.0 }
                        });
                        around.iter().sum::<f32>() / 4.0
                    },
                    |channels| channels.water_at(point).to_num(),
                ));
            }
            flow.push(channels.map_or(Vec2::ZERO, |channels| {
                Vec2::new(
                    channels.sample(&channels.flow_x, point).to_num(),
                    channels.sample(&channels.flow_y, point).to_num(),
                )
            }));
        }
    }
    let tiles = 0..TILES * TILES;
    WorldFields {
        ground,
        water,
        shore,
        flow,
        cover: tiles.clone().map(|i| cover_of(grid.biome[i], grid.moisture[i].to_num())).collect(),
        site: tiles
            .map(|i| Site {
                moisture: grid.moisture[i].to_num(),
                fertility: grid.fertility[i].to_num(),
                slope: grid.slope[i].to_num(),
                ore: grid.ore[i].to_num(),
            })
            .collect(),
        climate: grid.climate.id,
        wind: Vec2::new(grid.wind.0 as f32, grid.wind.1 as f32).try_normalize().unwrap_or(Vec2::X),
        identity: seed_base(seed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_shares_always_sum_to_one() {
        use Biome::*;
        for biome in [
            DeepWater, ShallowWater, Sand, Desert, Dunes, Steppe, Grassland, Forest, Hills, Mountain, Snow, Oasis, River,
            Ford, Cliff, Lake, Marsh, Wadi, SaltFlat, Hammada, Savanna, Scrub, Pine, OliveGrove, Alpine,
        ] {
            for moisture in [0.0, 0.3, 0.6, 1.0] {
                let sum: f32 = cover_of(biome, moisture).to_array().iter().sum();
                assert!((sum - 1.0).abs() < 1e-5, "{biome:?} sums to {sum}");
            }
        }
    }

    #[test]
    fn rain_greens_the_same_biome() {
        assert!(cover_of(Biome::Steppe, 0.7).lush > cover_of(Biome::Steppe, 0.1).lush);
        assert_eq!(cover_of(Biome::Dunes, 0.7).lush, 0.0);
    }
}
