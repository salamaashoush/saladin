use saladin_sim::*;
use saladin_sim::{biomes::*, content::*, terrain::*};
use std::collections::BTreeMap;

fn main() {
    let seed = compose_seed(3, 1);
    let grid = worldgrid::world_grid(seed);
    let rule = node_kinds().into_iter().find(|r| r.res_type == ResourceType::Stone).unwrap();
    let mut rows = BTreeMap::<String, (usize, Fx, Fx, Fx)>::new();
    for y in 0..WORLD_SIZE { for x in 0..WORLD_SIZE {
        let site = node_site(seed, Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"));
        if !biome_passable(site.biome) { continue; }
        let row = rows.entry(format!("{:?}", site.biome)).or_default();
        let weight = (rule.density)(&site);
        row.0 += 1; row.1 += site.slope; row.2 += weight; row.3 += weight * site.slope;
    }}
    for (biome, (count, slope, weight, weighted)) in rows {
        println!("{biome}: cells={count} slope={} weight={weight} weighted_slope={}",
            slope / Fx::from_num(count), weighted / weight.max(fx!("0.00001")));
    }
    let mut lake = (0, 0);
    for (index, biome) in grid.biome.iter().enumerate() {
        if *biome == Biome::Lake {
            lake.0 += 1;
            let gain = seed_bias(seed).elev_gain;
            let depth = surface_height(grid.water_level[index], gain) - surface_height(grid.tile_h[index], gain);
            lake.1 += usize::from(depth <= fx!("0.3"));
        }
    }
    println!("shallow lake cells={}/{}", lake.1, lake.0);
}
