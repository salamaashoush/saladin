use saladin_sim::*;
use saladin_sim::{terrain::*};

fn seed(base: u64, preset: u8) -> u64 {
    (compose_seed(base, preset) & u32::MAX as u64) | (5u64 << 32)
}

#[test]
fn world_surface_domains_agree_at_every_navigation_vertex() {
    for (base, preset) in [(1, 1), (4, 0), (3, 2)] {
        let seed = seed(base, preset);
        let grid = worldgrid::world_grid(seed);
        let surface = grid.surface().unwrap();
        let mut wet = 0;
        for y in 0..WORLD_SIZE {
            for x in 0..WORLD_SIZE {
                let p = V2::new(Fx::from_num(x) + fx!("0.5"), Fx::from_num(y) + fx!("0.5"));
                assert_eq!(
                    domain_point_passable(seed, Domain::Land, p),
                    is_passable(seed, x, y),
                    "land{base}/{preset} {x},{y}"
                );
                assert_eq!(
                    domain_point_passable(seed, Domain::Sea, p),
                    is_sailable(seed, x, y),
                    "sea{base}/{preset} {x},{y}"
                );
                let s = surface.sample(p);
                assert_eq!(ground_surface_at(seed, p.x, p.y), s.ground);
                assert_eq!(water_surface_at(seed, p.x, p.y), s.water);
                if let Some(water) = s.water {
                    assert!(water > s.ground);
                    wet += 1;
                }
            }
        }
        assert!(wet > 1000);
    }
}

#[test]
fn world_space_elevation_has_no_step_at_sea_level() {
    let sea = fx!("0.38");
    let tiny = Fx::from_bits(64);
    for gain in [fx!("0.9"), Fx::ONE, fx!("1.45")] {
        assert_eq!(surface::elevation(sea, gain), Fx::ZERO);
        assert!(
            surface::elevation(sea + tiny, gain) - surface::elevation(sea - tiny, gain)
                < tiny * fx!("10")
        );
    }
}

#[test]
fn an_estuary_preserves_channel_depth_across_the_ocean_label() {
    let grid = worldgrid::world_grid(seed(1, 1));
    let surface = grid.surface().unwrap();
    let river = surface.sample(V2::new(fx!("177"), fx!("345.5")));
    let mouth = surface.sample(V2::new(fx!("177"), fx!("346")));
    assert_eq!(river.water, mouth.water);
    assert!(mouth.depth() > fx!("0.7"), "a river cannot end at a sea-level bed wall");
    assert!((mouth.ground-river.ground).abs()<fx!("0.15"));
}

#[test]
fn canonical_channels_stay_wet_and_descend_through_every_receiver_join() {
    let mut edges = 0;
    let mut lake_joins = 0;
    let center = |i: usize| V2::new(
        Fx::from_num(i % WORLD_SIZE as usize) + fx!("0.5"),
        Fx::from_num(i / WORLD_SIZE as usize) + fx!("0.5"),
    );
    for (base, preset) in [(1, 1), (4, 0), (3, 2), (11, 3)] {
        let grid = worldgrid::world_grid(seed(base, preset));
        let channel = grid.channels().unwrap();
        let surface = grid.surface().unwrap();
        for i in 0..channel.flow.len() {
            if !channel.active[i] || channel.flow[i] < 0 { continue; }
            let j = channel.flow[i] as usize;
            let from = center(i);
            let to = center(j);
            let mut previous = surface.water_level(from);
            for step in 0..=16 {
                let point = from.add(to.sub(from).scale(Fx::from_num(step) / fx!("16")));
                let sample = surface.sample(point);
                let water = sample.water.unwrap_or_else(|| panic!(
                    "dry channel {base}/{preset} {i}->{j} at {point:?}: bed{} stage{}",
                    sample.ground, surface.water_level(point)));
                assert!(sample.depth() > ZERO);
                assert!(water <= previous + fx!("0.00001"),
                    "uphill canonical water {base}/{preset} {i}->{j} at {point:?}: {previous}->{water}");
                previous = water;
            }
            lake_joins += usize::from(grid.biome[j] == Biome::Lake);
            edges += 1;
        }
    }
    assert!(edges > 5000, "too few channels exercised");
    assert!(lake_joins > 0, "the fixtures contain no channel-to-lake joins");
}
