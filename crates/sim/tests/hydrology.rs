use saladin_sim::{biomes::Biome, worldgrid::world_grid, *};
use saladin_sim::{biomes::*, terrain::*};

#[test]
fn upland_lakes_have_local_level_surfaces() {
    let n = WORLD_SIZE as usize;
    let mut upland = 0;
    let mut interiors = 0;
    for base in [3, 12, 21, 42] {
        for preset in 0..4 {
            let seed = compose_seed(base, preset);
            let grid = world_grid(seed);
            for y in 1..n - 1 {
                for x in 1..n - 1 {
                    let i = y * n + x;
                    if grid.biome[i] != Biome::Lake {
                        continue;
                    }
                    let pos = V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"));
                    let level = water_surface_at(seed, pos.x, pos.y).unwrap();
                    for ci in [y * (n + 1) + x, y * (n + 1) + x + 1, (y + 1) * (n + 1) + x, (y + 1) * (n + 1) + x + 1] {
                        assert_eq!(grid.corner_h[ci], grid.water_level[i], "lake shoreline {base}/{preset} at {x},{y}");
                    }
                    if level > Fx::ONE {
                        upland += 1;
                    }
                    for ny in y - 1..=y + 1 {
                        for nx in x - 1..=x + 1 {
                            let j = ny * n + nx;
                            if grid.biome[j] == Biome::Lake {
                                assert_eq!(grid.water_level[i], grid.water_level[j], "uneven lake {base}/{preset} at {x},{y}");
                            }
                        }
                    }
                    if (y - 1..=y + 1).all(|ny| (x - 1..=x + 1).all(|nx| grid.biome[ny * n + nx] == Biome::Lake)) {
                        interiors += 1;
                        for ci in [y * (n + 1) + x, y * (n + 1) + x + 1, (y + 1) * (n + 1) + x, (y + 1) * (n + 1) + x + 1] {
                            assert_eq!(grid.corner_h[ci], grid.water_level[i], "lake mesh differs from water surface");
                        }
                    }
                }
            }
        }
    }
    assert!(upland > 100, "inland lakes have collapsed to the ocean plane");
    assert!(interiors > 100, "no broad lake surfaces were exercised");
}

#[test]
fn ocean_is_level_and_water_queries_follow_biomes() {
    let n = WORLD_SIZE as usize;
    for preset in 0..4 {
        let seed = compose_seed(12, preset);
        let grid = world_grid(seed);
        let mut ocean_level = None;
        let mut ocean_tiles = 0;
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                let pos = V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"));
                let surface = water_surface_at(seed, pos.x, pos.y);
                assert_eq!(surface.is_some(), biomes::biome_is_water(grid.biome[i]));
                if matches!(grid.biome[i], Biome::DeepWater | Biome::ShallowWater) {
                    let level = *ocean_level.get_or_insert(surface.unwrap());
                    assert_eq!(surface, Some(level));
                    assert_eq!(surface_height(grid.tile_h[i], seed_bias(seed).elev_gain), level, "ocean mesh {preset} at {x},{y}");
                    ocean_tiles += 1;
                }
            }
        }
        assert!(ocean_tiles > 1000);
    }
}

#[test]
fn river_discharge_includes_upstream_rain_and_upland_channels_stay_high() {
    let mut fed = 0;
    let mut high = 0;
    for base in [3, 12, 21, 42] {
        let seed = compose_seed(base, 2);
        let grid = world_grid(seed);
        for i in 0..grid.biome.len() {
            assert!(grid.discharge[i] >= grid.moisture[i]);
            if matches!(grid.biome[i], Biome::River | Biome::Ford) {
                fed += usize::from(grid.discharge[i] > Fx::ONE);
                high += usize::from(grid.tile_h[i] > fx!("0.6"));
            }
        }
    }
    assert!(fed > 100);
    assert!(high > 100, "upland rivers cut artificial ocean-depth trenches");
}

#[test]
fn dry_closed_basins_below_sea_level_still_carry_soil() {
    let mut below_sea_land = 0;
    for base in [1, 3, 7, 11, 12, 14, 21, 23, 24, 42] {
        for preset in 0..4 {
            let seed = compose_seed(base, preset);
            let grid = world_grid(seed);
            let sea = grid.biome.iter().position(|&b| b == Biome::DeepWater)
                .map(|i| grid.water_level[i]).expect("open ocean");
            for i in 0..grid.biome.len() {
                if grid.tile_h[i] >= sea || !biome_passable(grid.biome[i]) {
                    continue;
                }
                below_sea_land += 1;
                assert!(
                    grid.fertility[i] > Fx::ZERO,
                    "dry basin lost its soil at seed {base}/{preset}, {},{} ({:?})",
                    i % WORLD_SIZE as usize, i / WORLD_SIZE as usize, grid.biome[i]
                );
            }
        }
    }
    assert!(below_sea_land > 0, "no dry closed basin was exercised");
}
