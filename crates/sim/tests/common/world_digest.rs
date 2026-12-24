use saladin_sim::*;
use saladin_sim::{content::*, terrain::*};

pub fn digest(seed: u64) -> u64 {
    let grid = worldgrid::world_grid(seed);
    let mut digest = 0xcbf29ce484222325u64;
    let mut word = |value: u64| {
        for byte in value.to_le_bytes() {
            digest = (digest ^ byte as u64).wrapping_mul(0x100000001b3);
        }
    };
    for field in [&grid.corner_h, &grid.tile_h, &grid.water_level, &grid.discharge,
        &grid.moisture, &grid.slope, &grid.belt, &grid.temp, &grid.fertility, &grid.ore] {
        for value in field { word(value.to_bits() as u64); }
    }
    for biome in &grid.biome { word(*biome as u64); }
    for region in region_grid(seed) { word(*region as u64); }
    for region in water_region_grid(seed) { word(*region as u64); }
    for slot in 0..8 {
        let point = start_point(seed, slot);
        word(point.x.to_bits() as u64); word(point.y.to_bits() as u64);
    }
    for node in scatter_nodes(seed, &node_kinds()) {
        word(node.pos.x.to_bits() as u64); word(node.pos.y.to_bits() as u64);
        word(node.res_type as u64); word(node.yield_ as u64); word(node.regen as u64);
    }
    digest
}
