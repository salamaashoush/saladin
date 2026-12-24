use saladin_sim::*;
use saladin_sim::{biomes::*, terrain::*};

#[test]
fn archipelago_uplands_preserve_islands_that_require_a_fleet() {
    check_islands(4);
}

#[test]
fn eroded_archipelagos_preserve_islands_that_require_a_fleet() {
    check_islands(5);
}

fn check_islands(generation: u64) {
    let mut multiple_islands = 0;
    let mut separate_opponents = 0;
    let footprint = KEEP_FOOTPRINT;
    for base in 1..=20 {
        let seed = (compose_seed(base, 3) & u32::MAX as u64) | (generation << 32);
        multiple_islands += usize::from(start_regions(seed).len() >= 2);
        let a = find_keep_site(seed, 0, footprint);
        let b = find_keep_site(seed, 1, footprint);
        separate_opponents += usize::from(region_at(seed, a.x, a.y) != region_at(seed, b.x, b.y));
    }
    // Most archipelagos must offer multiple homes; a substantial share of
    // two-player matches must require sea transport, not only reward it.
    assert!(multiple_islands >= 12,
        "only {multiple_islands}/20 archipelagos have multiple seatable islands; {separate_opponents}/20 split the first opponents");
    assert!(separate_opponents >= 8,
        "only {separate_opponents}/20 archipelagos require the first opponents to cross the sea");
}

#[test]
fn seeds_change_the_coarse_landmass_instead_of_repainting_one_outline() {
    let masks: Vec<Vec<_>> = [1, 3, 4, 8, 11, 19, 40, 91].into_iter().map(|base| {
        let grid = worldgrid::world_grid(compose_seed(base, 0));
        (4..WORLD_SIZE).step_by(8).flat_map(|y| (4..WORLD_SIZE).step_by(8).map(move |x| {
            !matches!(water_class(grid.biome[(y * WORLD_SIZE + x) as usize]), WaterClass::Sea | WaterClass::Shoal)
        })).collect()
    }).collect();
    let mut difference = 0;
    let mut compared = 0;
    for (index, a) in masks.iter().enumerate() {
        for b in &masks[index + 1..] {
            difference += a.iter().zip(b).filter(|(a, b)| a != b).count();
            compared += a.len();
        }
    }
    assert!(difference * 100 >= compared * 18,
        "only {}% of coarse land/water cells differ between seeds", difference * 100 / compared);
}
