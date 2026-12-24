use saladin_sim::*;
use saladin_sim::{biomes::*, terrain::*};
use std::time::Instant;
fn center(i: usize) -> V2 {
    V2::new(
        Fx::from_num(i % 384) + fx!("0.5"),
        Fx::from_num(i / 384) + fx!("0.5"),
    )
}
fn main() {
    let n = WORLD_SIZE as usize;
    let generation = std::env::args().nth(1).and_then(|v| v.parse::<u64>().ok());
    for (base, preset) in [(1, 1), (4, 0), (8, 0), (3, 2), (11, 3)] {
        let seed = compose_seed(base, preset);
        let seed = generation.map_or(seed, |generation| {
            (seed & u32::MAX as u64) | (generation << 32)
        });
        let start = Instant::now();
        let g = worldgrid::world_grid(seed);
        let generated = start.elapsed();
        let field = g.channels().unwrap();
        let mut count = [0usize; 25];
        for b in &g.biome {
            count[*b as usize] += 1
        }
        let mut best = (Fx::MAX, 0);
        for i in 0..n * n {
            if g.biome[i] != Biome::River {
                continue;
            }
            let x = (i % n) as i32;
            let y = (i / n) as i32;
            if x < 35 || y < 35 || x > 349 || y > 349 {
                continue;
            }
            let radius = field.radius[i];
            let d = (radius - fx!("3")).abs()
                + Fx::from_num((x - 192).abs() + (y - 192).abs()) / fx!("100");
            if d < best.0 {
                best = (d, i)
            }
        }
        let mut levels_up = 0;
        let mut sample_up = 0;
        for i in 0..n * n {
            let j = field.flow[i];
            if j < 0
                || !field.active[i]
                || !matches!(
                    g.biome[j as usize],
                    Biome::River
                        | Biome::Ford
                        | Biome::Lake
                        | Biome::DeepWater
                        | Biome::ShallowWater
                )
            {
                continue;
            }
            let j = j as usize;
            if field.center_levels[j] > field.center_levels[i] + fx!("0.00001") {
                levels_up += 1
            }
            let a = center(i);
            let b = center(j);
            let mut prev = field.visible_height(a);
            for k in 1..=8 {
                let p = a.add(b.sub(a).scale(Fx::from_num(k) / fx!("8")));
                let h = field.visible_height(p);
                if h > prev + fx!("0.00001") {
                    sample_up += 1
                }
                prev = h;
            }
        }
        let t = Instant::now();
        let mut legal = 0;
        for i in 0..n * n {
            let p = V2::new(
                Fx::from_num(i % n) + fx!("0.5"),
                Fx::from_num(i / n) + fx!("0.5"),
            );
            legal += usize::from(
                domain_point_passable(seed, Domain::Land, p)
                    || domain_point_passable(seed, Domain::Sea, p),
            );
        }
        let queries = t.elapsed();
        let high = (0..n * n)
            .filter(|&i| biome_passable(g.biome[i]))
            .max_by_key(|&i| ground_surface_at(seed, center(i).x, center(i).y))
            .unwrap();
        println!(
            "highland_camera={},{} height={}",
            high % n,
            high / n,
            ground_surface_at(seed, center(high).x, center(high).y)
        );
        println!(
            "{base}/{preset} gen_ms={} query_ms={} ocean={} lake={} river={} ford={} land={} visible_up={} anchor_up={} camera={},{} radius={} count={:?}",
            generated.as_millis(),
            queries.as_millis(),
            count[Biome::DeepWater as usize] + count[Biome::ShallowWater as usize],
            count[Biome::Lake as usize],
            count[Biome::River as usize],
            count[Biome::Ford as usize],
            legal,
            sample_up,
            levels_up,
            best.1 % n,
            best.1 / n,
            field.radius[best.1],
            count
        );
    }
}
