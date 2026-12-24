use saladin_sim::*;
use saladin_sim::{biomes::*, terrain::*};

#[test]
fn mainland_starts_offer_connected_space_for_a_town() {
    check_mainland_towns(4);
}

#[test]
fn eroded_mainland_starts_offer_connected_space_for_a_town() {
    check_mainland_towns(5);
}

fn check_mainland_towns(generation: u64) {
    for base in [1, 3, 12, 777] {
        for preset in 0..3 {
            let seed = (compose_seed(base, preset) & u32::MAX as u64) | (generation << 32);
            let world = worldgrid::world_grid(seed);
            let regions = region_grid(seed);
            let mut sites = Vec::new();
            for slot in 0..8 {
                let keep = find_keep_site(seed, slot, KEEP_FOOTPRINT);
                let (x, y) = (keep.x.to_num::<i32>(), keep.y.to_num::<i32>());
                let region = region_at(seed, keep.x, keep.y);
                let mut room = 0;
                for dy in -12..=12 {
                    for dx in -12..=12 {
                        let (tx, ty) = (x + dx, y + dy);
                        if tx < 0 || ty < 0 || tx >= WORLD_SIZE || ty >= WORLD_SIZE { continue; }
                        let i = (ty * WORLD_SIZE + tx) as usize;
                        room += usize::from(regions[i] == region && biome_buildable(world.biome[i])
                            && world.slope[i] <= BUILD_SLOPE_MAX);
                    }
                }
                assert!(room >= 400, "seed{base}/{preset} slot{slot}: only{room}/625 usable town tiles at{x},{y}");
                for other in &sites {
                    assert!(dist2(keep, *other) >= fx!("2500"), "starting towns collide in {base}/{preset}");
                }
                sites.push(keep);
            }
        }
    }
}
