//! Lays a `GameMap` from finished ground.

use super::*;
use crate::biomes::{Biome, biome_sailable};
use crate::worldgen::{APRON, Lie, PLAY, SIDE, World, build, pace, tile_index};

pub(super) fn generate(spec: MapSpec, threads: Option<usize>) -> GameMap {
    let world = build(spec, threads);
    let size = PLAY as i32;
    let cells: Vec<usize> = (0..PLAY * PLAY).map(|k| tile_index(k % PLAY, k / PLAY)).collect();
    let g = &world.landscape;

    let covers: Vec<Biome> = cells.iter().map(|&i| g.cover[i].biome()).collect();
    let tiles: Vec<TileInfo> = cells
        .iter()
        .enumerate()
        .map(|(k, &i)| TileInfo {
            cover: covers[k],
            facet: facet(&world, k, i),
            province: world.province[k],
            slope: g.slope[i],
            soil: g.fertility[i],
            ore: g.ore[i],
            rain: g.rain[i],
            road: g.road[i] == Fx::ONE,
        })
        .collect();

    let marine: Vec<bool> = covers.iter().map(|b| biome_sailable(*b)).collect();
    // Lakes carry boats of their own, apart from the sea.
    let sail: Vec<bool> = covers.iter().map(|b| biome_sailable(*b) || *b == Biome::Lake).collect();
    let land = world.walkable.clone();
    let mut land_region = label_regions(size, &land);
    // A site belongs to the ground before its gates, though none can stand in it.
    for s in &world.sites {
        let door = s.at.step(0, s.kind.reach() + 1);
        let around = land_region[(door.ty * size + door.tx) as usize];
        let r = s.kind.reach();
        for (dx, dy) in (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|&(dx, dy)| s.kind.covers(dx, dy)) {
            let t = s.at.step(dx, dy);
            land_region[(t.ty * size + t.tx) as usize] = around;
        }
    }
    let sea_region = label_regions(size, &sail);
    let salt: Vec<RegionId> = sea_region.iter().zip(&marine).map(|(r, m)| if *m { *r } else { NO_REGION }).collect();
    let cost = cells.iter().map(|&i| pace(g.cover[i], g.slope[i], g.road[i] == Fx::ONE)).collect();
    let seats = world
        .seats
        .iter()
        .map(|s| Seat { keep: s.keep, region: land_region[(s.keep.ty * size + s.keep.tx) as usize] })
        .collect();
    let n = cells.len();
    GameMap {
        spec,
        size,
        tiles,
        main_sea: largest_region(&salt),
        land: Going { open: land, cost, region: land_region },
        sea: Going { open: sail, cost: vec![Fx::ONE; n], region: sea_region },
        surface: surface(&world, &marine),
        buildable: world.buildable,
        curved_banks: true,
        plan: MapPlan {
            provinces: world.provinces,
            crossings: world.crossings,
            borders: world.borders,
            sites: world.sites,
            roads: world.roads,
            rivers: world.rivers,
        },
        seats,
        nodes: world.nodes,
        landscape: Some(world.landscape),
        digest: 0,
    }
}

fn facet(w: &World, k: usize, i: usize) -> Facet {
    let g = &w.landscape;
    if g.shore[i] < Fx::ZERO {
        Facet::Bed
    } else if w.cliffs[k] {
        Facet::Scarp
    } else if g.shore[i] < 2 {
        Facet::Shore
    } else if g.ground[i] > crate::fx!("4.2") {
        Facet::Crest
    } else if matches!(w.lie[k], Lie::Flat | Lie::Wet) {
        Facet::Flat
    } else {
        Facet::Slope
    }
}

/// Bed and water on the half-tile lattice. Odd vertices are tile centres.
fn surface(w: &World, marine: &[bool]) -> SurfaceGrid {
    let g = &w.landscape;
    let side = PLAY * 2 + 1;
    let vertex = |field: &dyn Fn(usize) -> Fx| -> Vec<Fx> {
        (0..side * side)
            .map(|v| {
                let (x, y) = (v % side + 2 * APRON - 1, v / side + 2 * APRON - 1);
                let (ax, ay) = (x / 2, y / 2);
                let (bx, by) = (x.div_ceil(2), y.div_ceil(2));
                (field(ay * SIDE + ax) + field(ay * SIDE + bx) + field(by * SIDE + ax) + field(by * SIDE + bx)) / 4
            })
            .collect()
    };
    let (ground, water) = (vertex(&|i| g.ground[i]), vertex(&|i| g.water[i]));
    let cells = side - 1;
    let wettable = (0..cells * cells)
        .map(|c| {
            let i = tile_index(c % cells / 2, c / cells / 2);
            [i, i - 1, i + 1, i - SIDE, i + SIDE, i - SIDE - 1, i - SIDE + 1, i + SIDE - 1, i + SIDE + 1].iter().any(|&j| g.wet[j])
        })
        .collect();
    let diagonals = (0..cells * cells).map(|c| (c % cells + c / cells).is_multiple_of(2)).collect();
    let sea = (0..cells * cells).map(|c| marine[c / cells / 2 * PLAY + c % cells / 2]).collect();
    SurfaceGrid::new(side, crate::fx!("0.5"), ground, water, wettable, diagonals).with_sea(sea)
}
