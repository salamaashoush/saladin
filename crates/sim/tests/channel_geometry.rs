use saladin_sim::*;
use saladin_sim::{terrain::*};
fn center(i: usize) -> V2 {
    V2::new(
        Fx::from_num(i % 384) + fx!("0.5"),
        Fx::from_num(i / 384) + fx!("0.5"),
    )
}
#[test]
fn rainfall_flux_is_conserved_and_the_drawn_channel_flows_downstream() {
    let mut paths = 0;
    let mut lake_joins = 0;
    for (base, preset) in [
        (1, 1),
        (4, 0),
        (8, 0),
        (3, 2),
        (11, 3),
        (12, 2),
        (21, 2),
        (42, 2),
        (7, 2),
    ] {
        let seed = hydrology_seed(base, preset);
        let g = worldgrid::world_grid(seed);
        let f = g.channels().unwrap();
        let mut total = g.moisture.clone();
        for i in 0..f.flow.len() {
            if f.flow[i] >= 0 {
                total[f.flow[i] as usize] += g.discharge[i]
            }
        }
        assert_eq!(total, g.discharge, "rainfall flux {base}/{preset}");
        assert_eq!(
            g.hydrology.as_ref().unwrap().balance.rainfall,
            g.hydrology.as_ref().unwrap().balance.land_loss + g.hydrology.as_ref().unwrap().balance.basin_loss + g.hydrology.as_ref().unwrap().balance.outflow,
            "water budget {base}/{preset}"
        );
        for i in 0..f.flow.len() {
            if !f.active[i] || f.flow[i] < 0 {
                continue;
            }
            let j = f.flow[i] as usize;
            assert!(
                f.center_levels[i] >= f.center_levels[j],
                "hydraulic backwater {base}/{preset} {i}->{j}: {:?}/{:?} levels{}/{} flux{}/{}",
                g.biome[i],
                g.biome[j],
                f.center_levels[i],
                f.center_levels[j],
                g.hydrology.as_ref().unwrap().runoff[i],
                g.hydrology.as_ref().unwrap().runoff[j]
            );
            let a = center(i);
            let b = center(j);
            let mut previous = f.visible_height(a);
            for k in 1..=8 {
                let p = a.add(b.sub(a).scale(Fx::from_num(k) / fx!("8")));
                assert!(
                    f.water_at(p) <= Fx::ZERO,
                    "lost channel flux {base}/{preset} {i}->{j} at {p:?}"
                );
                let h = f.visible_height(p);
                assert!(
                    h <= previous + fx!("0.00001"),
                    "uphill mesh {base}/{preset} {i}->{j}: {previous}->{h}"
                );
                previous = h;
            }
            lake_joins += usize::from(g.biome[j] == Biome::Lake);
            paths += 1;
        }
    }
    assert!(paths > 5000);
    assert!(lake_joins > 10);
}
#[test]
fn point_domains_match_the_authoritative_coverage_in_every_grid_cell() {
    let seed = hydrology_seed(4, 0);
    let g = worldgrid::world_grid(seed);
    let f = g.channels().unwrap();
    for i in 0..g.biome.len() {
        let p = center(i);
        assert_eq!(
            domain_point_passable(seed, Domain::Sea, p),
            is_sailable(seed, (i % 384) as i32, (i / 384) as i32),
            "{i} {:?} water{} deep{} affected{}",
            g.biome[i],
            f.water[i],
            f.deep[i],
            f.affected(p)
        );
        assert_eq!(
            domain_point_passable(seed, Domain::Land, p),
            is_passable(seed, (i % 384) as i32, (i / 384) as i32)
        );
        for dy in [-fx!("0.4"), ZERO, fx!("0.4")] {
            for dx in [-fx!("0.4"), ZERO, fx!("0.4")] {
                let q = p.add(V2::new(dx, dy));
                if domain_point_passable(seed, Domain::Sea, q) && f.affected(q) {
                    assert!(f.water_at(q) <= ZERO);
                }
                assert!(
                    !(domain_point_passable(seed, Domain::Land, q)
                        && domain_point_passable(seed, Domain::Sea, q))
                );
            }
        }
    }
}

fn hydrology_seed(base: u64, preset: u8) -> u64 {
    (saladin_sim::terrain::compose_seed(base, preset) & u32::MAX as u64) | (3u64 << 32)
}
