use crate::{
    Fx,
    climate::{ClimateArchetype, coarse_dryness, sea_level_temp},
    constants::WORLD_SIZE,
    fx,
};
use std::collections::VecDeque;
const N: usize = WORLD_SIZE as usize;
const NONE: usize = usize::MAX;
const BASIN_DEPTH: Fx = fx!("0.022");
const SALT_DRYNESS: Fx = fx!("0.50");
const NEIGHBORS: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct WaterBalance {
    pub rainfall: Fx,
    pub land_loss: Fx,
    pub basin_loss: Fx,
    pub outflow: Fx,
}

pub(crate) struct BasinPlan {
    pub lake: Vec<bool>,
    pub salt: Vec<bool>,
    pub levels: Vec<Fx>,
    pub runoff: Vec<Fx>,
    pub reference_runoff: Fx,
    pub balance: WaterBalance,
}
struct Basin {
    cells: Vec<usize>,
    outlet: usize,
    spill: Fx,
}

pub(crate) struct BasinInputs<'a> {
    pub ground: &'a [Fx],
    pub filled: &'a [Fx],
    pub flow: &'a [i32],
    pub order: &'a [usize],
    pub ocean: &'a [bool],
    pub rain: &'a [Fx],
    pub temperature: &'a [Fx],
    pub climate: &'a ClimateArchetype,
    pub sea: Fx,
}

fn evaporation(climate: &ClimateArchetype, y: usize, temperature: Fx) -> Fx {
    // Preserve the climate's dry-basin boundary at its reference rainfall;
    // local rain, temperature and imported runoff decide the actual balance.
    let reference =
        (climate.target_precip + coarse_dryness(climate, y) - SALT_DRYNESS).max(Fx::ZERO);
    let sea_temperature = sea_level_temp(climate, y);
    if sea_temperature <= Fx::ZERO {
        return Fx::ZERO;
    }
    reference * (temperature / sea_temperature).clamp(Fx::ZERO, Fx::ONE)
}

pub(crate) fn classify(input: BasinInputs<'_>) -> BasinPlan {
    let BasinInputs {
        ground,
        filled,
        flow,
        order,
        ocean,
        rain,
        temperature,
        climate,
        sea,
    } = input;
    let mut rank = vec![0; N * N];
    for (position, &i) in order.iter().enumerate() {
        rank[i] = position;
    }
    let mut labels = vec![NONE; N * N];
    let mut seen = vec![false; N * N];
    let mut basins = Vec::new();
    for start in 0..N * N {
        if seen[start] || ocean[start] || filled[start] <= ground[start] {
            continue;
        }
        let mut cells = vec![start];
        let mut head = 0;
        seen[start] = true;
        let mut deepest = Fx::ZERO;
        while head < cells.len() {
            let i = cells[head];
            head += 1;
            deepest = deepest.max(filled[i] - ground[i]);
            for (dx, dy) in NEIGHBORS {
                let x = (i % N) as i32 + dx;
                let y = (i / N) as i32 + dy;
                if x < 0 || y < 0 || x >= N as i32 || y >= N as i32 {
                    continue;
                }
                let j = y as usize * N + x as usize;
                if !seen[j] && !ocean[j] && filled[j] > ground[j] {
                    seen[j] = true;
                    cells.push(j);
                }
            }
        }
        if deepest <= BASIN_DEPTH {
            continue;
        }
        let outlet = *cells.iter().max_by_key(|&&i| rank[i]).unwrap();
        let spill = filled[start];
        assert!(cells.iter().all(|&i| filled[i] == spill));
        for &i in &cells {
            labels[i] = basins.len();
        }
        basins.push(Basin {
            cells,
            outlet,
            spill,
        });
    }
    let count = N * N + basins.len();
    let mut downstream = vec![None; count];
    let mut enabled = vec![true; count];
    let mut water = vec![Fx::ZERO; count];
    let mut loss = vec![Fx::ZERO; count];
    let mut balance = WaterBalance::default();
    let evaporation: Vec<_> = (0..N * N)
        .map(|i| evaporation(climate, i / N, temperature[i]))
        .collect();
    let node = |i: usize| {
        if labels[i] == NONE {
            i
        } else {
            N * N + labels[i]
        }
    };
    let mut source_sum = Fx::ZERO;
    let mut source_count = 0;
    for i in 0..N * N {
        balance.rainfall += rain[i];
        let direct = (rain[i] - evaporation[i]).max(Fx::ZERO);
        if !ocean[i] && direct > Fx::ZERO {
            source_sum += direct;
            source_count += 1;
        }
        if labels[i] != NONE {
            enabled[i] = false;
            continue;
        }
        water[i] = if ocean[i] { rain[i] } else { direct };
        balance.land_loss += rain[i] - water[i];
        if flow[i] >= 0 {
            downstream[i] = Some(node(flow[i] as usize));
        }
    }
    for (index, basin) in basins.iter().enumerate() {
        let i = N * N + index;
        for &cell in &basin.cells {
            water[i] += rain[cell];
            loss[i] += evaporation[cell];
        }
        if flow[basin.outlet] >= 0 {
            downstream[i] = Some(node(flow[basin.outlet] as usize));
        }
        assert_ne!(downstream[i], Some(i));
    }
    let mut indegree = vec![0usize; count];
    for (i, target) in downstream.iter().enumerate() {
        if enabled[i] {
            if let Some(j) = target {
                indegree[*j] += 1
            }
        }
    }
    let mut queue: VecDeque<_> = (0..count)
        .filter(|&i| enabled[i] && indegree[i] == 0)
        .collect();
    let mut lake = vec![false; N * N];
    let mut salt = vec![false; N * N];
    let mut levels = vec![sea; N * N];
    let mut runoff = vec![Fx::ZERO; N * N];
    let mut visited = 0;
    while let Some(i) = queue.pop_front() {
        visited += 1;
        let input = water[i];
        if i >= N * N {
            let basin = &basins[i - N * N];
            let permanent = input > Fx::ZERO && input >= loss[i];
            let consumed = input.min(loss[i]);
            water[i] -= consumed;
            balance.basin_loss += consumed;
            for &cell in &basin.cells {
                lake[cell] = permanent;
                salt[cell] =
                    !permanent && loss[i] > Fx::ZERO && filled[cell] - ground[cell] > BASIN_DEPTH;
                levels[cell] = if permanent { basin.spill } else { ground[cell] };
            }
            runoff[basin.outlet] = water[i];
        } else {
            runoff[i] = water[i];
        }
        let released = water[i];
        if let Some(j) = downstream[i] {
            water[j] += released;
            indegree[j] -= 1;
            if indegree[j] == 0 {
                queue.push_back(j)
            }
        } else {
            balance.outflow += released;
        }
    }
    assert_eq!(visited, enabled.iter().filter(|&&v| v).count());
    assert_eq!(
        balance.rainfall,
        balance.land_loss + balance.basin_loss + balance.outflow
    );
    BasinPlan {
        lake,
        salt,
        levels,
        runoff,
        reference_runoff: if source_count > 0 {
            source_sum / Fx::from_num(source_count)
        } else {
            Fx::ZERO
        },
        balance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_rain_fills_an_arid_basin_before_its_outlet_receives_water() {
        let climate = &crate::climate::CLIMATES[4];
        let a = 200 * N + 100;
        let b = a + 1;
        let feeder = a - N;
        let exit = b + 1;
        let mut ground = vec![Fx::ONE; N * N];
        ground[a] = fx!("0.2");
        ground[b] = fx!("0.3");
        let mut filled = ground.clone();
        filled[a] = fx!("0.5");
        filled[b] = fx!("0.5");
        let mut flow = vec![-1; N * N];
        flow[feeder] = a as i32;
        flow[a] = b as i32;
        flow[b] = exit as i32;
        let order: Vec<_> = (0..N * N)
            .filter(|&i| i != feeder && i != a && i != b && i != exit)
            .chain([feeder, a, b, exit])
            .collect();
        let ocean = vec![false; N * N];
        let temperature: Vec<_> = (0..N * N).map(|i| sea_level_temp(climate, i / N)).collect();
        let loss = evaporation(climate, a / N, temperature[a])
            + evaporation(climate, b / N, temperature[b]);
        assert!(coarse_dryness(climate, a / N) > SALT_DRYNESS);
        assert!(loss > Fx::ZERO);
        for surplus in [-loss / fx!("2"), fx!("2")] {
            let mut rain = vec![Fx::ZERO; N * N];
            rain[feeder] = evaporation(climate, feeder / N, temperature[feeder]) + loss + surplus;
            let p = classify(BasinInputs {
                ground: &ground,
                filled: &filled,
                flow: &flow,
                order: &order,
                ocean: &ocean,
                rain: &rain,
                temperature: &temperature,
                climate,
                sea: Fx::ZERO,
            });
            assert_eq!(
                p.balance.rainfall,
                p.balance.land_loss + p.balance.basin_loss + p.balance.outflow
            );
            if surplus > Fx::ZERO {
                assert!(p.lake[a] && p.lake[b]);
                assert!(!p.salt[a] && !p.salt[b]);
                assert_eq!(p.levels[a], filled[a]);
                assert_eq!(p.levels[b], filled[b]);
                assert_eq!(p.runoff[exit], surplus);
                assert_eq!(p.balance.basin_loss, loss);
            } else {
                assert!(!p.lake[a] && !p.lake[b]);
                assert!(p.salt[a] && p.salt[b]);
                assert_eq!(p.levels[a], ground[a]);
                assert_eq!(p.levels[b], ground[b]);
                assert_eq!(p.runoff[exit], Fx::ZERO);
                assert_eq!(p.balance.basin_loss, loss + surplus);
            }
        }
    }
}
