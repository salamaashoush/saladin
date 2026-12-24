use saladin_sim::*;
use saladin_sim::{pathfinding::*, terrain::*};

#[test]
fn a_cached_water_body_does_not_bridge_a_subtile_draft_barrier() {
    let seed=hydrology_seed(1,1);
    let from=V2::new(fx!("205.5"),fx!("112.5"));let to=V2::new(fx!("206.5"),fx!("112.5"));
    assert!(domain_point_passable(seed,Domain::Sea,from));
    assert!(domain_point_passable(seed,Domain::Sea,to));
    let path=AStar::new().find_path_validated_in(&|x,y|is_sailable(seed,x,y),&|_,_|ONE,from.x,from.y,to.x,to.y,MAX_EXPANSIONS,Smoothing::Exact,&|a,b|domain_segment_clear(seed,Domain::Sea,a,b));
    assert_ne!(path.last(),Some(&to));
    assert_ne!(water_region_at(seed,from.x,from.y),water_region_at(seed,to.x,to.y));
}

#[test]
fn freshwater_banks_share_the_channel_wading_depth() {
    let mut pools = 0;
    let mut shallows = 0;
    for (base, preset) in [(1, 1), (4, 0), (3, 2), (11, 3)] {
        let seed = hydrology_seed(base, preset);
        let grid = worldgrid::world_grid(seed);
        let field = grid.channels().unwrap();
        assert_eq!(
            grid.hydrology.as_ref().unwrap().balance.rainfall,
            grid.hydrology.as_ref().unwrap().balance.land_loss
                + grid.hydrology.as_ref().unwrap().balance.basin_loss
                + grid.hydrology.as_ref().unwrap().balance.outflow
        );
        for i in 0..grid.biome.len() {
            if grid.biome[i] == Biome::Lake {
                assert!(
                    field.depth[i] > fx!("0.3"),
                    "sailable shallow lake {base}/{preset} {i} depth{}",
                    field.depth[i]
                );
                pools += 1;
            }
            if grid.biome[i] == Biome::Marsh && field.water[i] <= ZERO {
                assert!(
                    field.depth[i] <= fx!("0.3"),
                    "wadeable deep marsh {base}/{preset} {i} depth{}",
                    field.depth[i]
                );
                let p = V2::new(
                    Fx::from_num(i % WORLD_SIZE as usize) + fx!("0.5"),
                    Fx::from_num(i / WORLD_SIZE as usize) + fx!("0.5"),
                );
                assert!(domain_point_passable(seed, Domain::Land, p));
                assert!(!domain_point_passable(seed, Domain::Sea, p));
                shallows += 1;
            }
        }
    }
    assert!(pools > 100);
    assert!(shallows > 100);
}

fn hydrology_seed(base: u64, preset: u8) -> u64 {
    (saladin_sim::terrain::compose_seed(base, preset) & u32::MAX as u64) | (3u64 << 32)
}
