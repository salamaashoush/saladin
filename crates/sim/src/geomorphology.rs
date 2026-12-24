use crate::{Fx, V2, WORLD_SIZE, fx, hash2, math::fx_sqrt, plates::Plates, terrain::seed_bias};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, VecDeque},
};

const STEP: usize = 4;
const SIDE: usize = WORLD_SIZE as usize / STEP + 1;
const NONE: usize = usize::MAX;

struct Edge {
    to: usize,
    length: Fx,
}
struct Triangle {
    ids: [usize; 3],
    origin: V2,
    b: V2,
    c: V2,
    inverse: Fx,
}
fn cross(a: V2, b: V2) -> Fx {
    a.x * b.y - a.y * b.x
}

pub(crate) fn form(seed: u64, source: &[Fx]) -> Vec<Fx> {
    let bias = seed_bias(seed);
    let sea = crate::terrain::SEA + bias.sea_shift;
    let sea_world = crate::surface::elevation(sea, bias.elev_gain);
    let plates = Plates::new(seed);
    let input = |p: V2| {
        let x = p.x.floor().to_num::<usize>().min(WORLD_SIZE as usize - 1);
        let y = p.y.floor().to_num::<usize>().min(WORLD_SIZE as usize - 1);
        let a = y * (WORLD_SIZE as usize + 1) + x;
        crate::surface::interpolate_quad(
            [
                source[a],
                source[a + 1],
                source[a + WORLD_SIZE as usize + 1],
                source[a + WORLD_SIZE as usize + 2],
            ],
            p.x - Fx::from_num(x),
            p.y - Fx::from_num(y),
            true,
        )
    };
    let mut positions = Vec::with_capacity(SIDE * SIDE);
    let mut submerged = Vec::with_capacity(SIDE * SIDE);
    let mut height = Vec::with_capacity(SIDE * SIDE);
    let mut uplift = Vec::with_capacity(SIDE * SIDE);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let jitter = |salt| (hash2(x as i32, y as i32, seed ^ salt) - fx!("0.5")) * fx!("1.2");
            let point = V2::new(
                Fx::from_num(x * STEP)
                    + if x == 0 || x == SIDE - 1 {
                        Fx::ZERO
                    } else {
                        jitter(0x4137)
                    },
                Fx::from_num(y * STEP)
                    + if y == 0 || y == SIDE - 1 {
                        Fx::ZERO
                    } else {
                        jitter(0x9471)
                    },
            );
            let raw = input(point);
            let rock = plates.sample(point.x, point.y);
            positions.push(point);
            submerged.push(raw <= sea);
            height.push((crate::surface::elevation(raw, bias.elev_gain) - sea_world).max(Fx::ZERO));
            uplift.push(fx!("0.02") * (fx!("0.15") + rock.belt * fx!("0.85")));
        }
    }
    let mut links = vec![Vec::<usize>::new(); positions.len()];
    let mut triangles = Vec::with_capacity((SIDE - 1) * (SIDE - 1) * 2);
    let mut areas = vec![Fx::ZERO; positions.len()];
    for y in 0..SIDE - 1 {
        for x in 0..SIDE - 1 {
            let a = y * SIDE + x;
            let b = a + 1;
            let c = a + SIDE;
            let d = c + 1;
            let faces = if hash2(x as i32, y as i32, seed ^ 0x2618) > fx!("0.5") {
                [[a, b, d], [a, d, c]]
            } else {
                [[a, b, c], [b, d, c]]
            };
            for ids in faces {
                let origin = positions[ids[0]];
                let b = positions[ids[1]].sub(origin);
                let c = positions[ids[2]].sub(origin);
                let area = cross(b, c);
                assert!(area > Fx::ZERO);
                for &i in &ids {
                    areas[i] += area / fx!("6");
                    for &j in &ids {
                        if i != j && !links[i].contains(&j) {
                            links[i].push(j);
                        }
                    }
                }
                triangles.push(Triangle {
                    ids,
                    origin,
                    b,
                    c,
                    inverse: Fx::ONE / area,
                });
            }
        }
    }
    let edges: Vec<Vec<Edge>> = links
        .into_iter()
        .enumerate()
        .map(|(i, mut neighbors)| {
            neighbors.sort_unstable();
            neighbors
                .into_iter()
                .map(|to| Edge {
                    to,
                    length: positions[i].sub(positions[to]).len(),
                })
                .collect()
        })
        .collect();
    let mut ocean = vec![false; positions.len()];
    let mut queue = VecDeque::new();
    for i in 0..positions.len() {
        if submerged[i]
            && (i % SIDE == 0 || i % SIDE == SIDE - 1 || i / SIDE == 0 || i / SIDE == SIDE - 1)
        {
            ocean[i] = true;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        for edge in &edges[i] {
            if submerged[edge.to] && !ocean[edge.to] {
                ocean[edge.to] = true;
                queue.push_back(edge.to);
            }
        }
    }
    let mouths: Vec<_> = (0..positions.len())
        .filter(|&i| ocean[i] && edges[i].iter().any(|e| !ocean[e.to]))
        .collect();
    let mut next = height.clone();
    for _ in 0..96 {
        let mut visited = ocean.clone();
        let mut filled = height.clone();
        let mut receiver = vec![NONE; positions.len()];
        let mut distance = vec![Fx::ONE; positions.len()];
        let mut order = Vec::with_capacity(positions.len());
        let mut frontier = BinaryHeap::new();
        for &i in &mouths {
            frontier.push(Reverse((Fx::ZERO, i)));
        }
        while let Some(Reverse((level, i))) = frontier.pop() {
            order.push(i);
            for edge in &edges[i] {
                let j = edge.to;
                if visited[j] {
                    continue;
                }
                visited[j] = true;
                filled[j] = height[j].max(level + Fx::from_bits(1));
                receiver[j] = i;
                distance[j] = edge.length;
                frontier.push(Reverse((filled[j], j)));
            }
        }
        let mut area = areas.clone();
        for &i in order.iter().rev() {
            let j = receiver[i];
            if j != NONE {
                let flow = area[i];
                area[j] += flow;
            }
        }
        next.copy_from_slice(&height);
        for &i in &order {
            if ocean[i] {
                next[i] = Fx::ZERO;
                continue;
            }
            let j = receiver[i];
            if j == NONE {
                continue;
            }
            let forcing = height[i] + uplift[i];
            let erosion = fx!("0.04") * fx_sqrt(area[i]) / distance[i];
            let incised = (forcing + erosion * next[j]) / (Fx::ONE + erosion);
            next[i] = incised
                .min(forcing)
                .min(next[j] + distance[i] * fx!("0.15"));
        }
        std::mem::swap(&mut height, &mut next);
    }
    let highest = height.iter().copied().max().unwrap().max(fx!("0.01"));
    let scale = fx!("4.2") * bias.relief_gain / highest;
    let mut out = source.to_vec();
    for y in 0..=WORLD_SIZE as usize {
        for x in 0..=WORLD_SIZE as usize {
            let i = y * (WORLD_SIZE as usize + 1) + x;
            if source[i] <= sea {
                continue;
            }
            let point = V2::new(Fx::from_num(x), Fx::from_num(y));
            let cx = (x / STEP).min(SIDE - 2);
            let cy = (y / STEP).min(SIDE - 2);
            let mut value = None;
            'cell: for ny in cy.saturating_sub(1)..=(cy + 1).min(SIDE - 2) {
                for nx in cx.saturating_sub(1)..=(cx + 1).min(SIDE - 2) {
                    let start = (ny * (SIDE - 1) + nx) * 2;
                    for triangle in &triangles[start..start + 2] {
                        let p = point.sub(triangle.origin);
                        let u = cross(p, triangle.c) * triangle.inverse;
                        let v = cross(triangle.b, p) * triangle.inverse;
                        let epsilon = Fx::from_bits(64);
                        if u >= -epsilon && v >= -epsilon && u + v <= Fx::ONE + epsilon {
                            let [a, b, c] = triangle.ids;
                            value = Some(
                                height[a]
                                    + (height[b] - height[a]) * u
                                    + (height[c] - height[a]) * v,
                            );
                            break 'cell;
                        }
                    }
                }
            }
            let generated = sea_world + value.expect("the planar graph covers the map") * scale;
            let natural = crate::surface::elevation(source[i], bias.elev_gain);
            let coast = ((source[i] - sea) / fx!("0.04")).clamp(Fx::ZERO, Fx::ONE);
            let blend = coast * coast * (fx!("3") - fx!("2") * coast);
            out[i] = crate::surface::elevation_parameter(
                natural + (generated - natural) * blend,
                bias.elev_gain,
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn island() -> Vec<Fx> {
        (0..=WORLD_SIZE)
            .flat_map(|y| {
                (0..=WORLD_SIZE).map(move |x| {
                    let distance = (x - WORLD_SIZE / 2).abs().max((y - WORLD_SIZE / 2).abs());
                    if distance < 120 {
                        fx!("0.58")
                    } else {
                        fx!("0.25")
                    }
                })
            })
            .collect()
    }

    #[test]
    fn erosion_preserves_submerged_straits_and_separates_ridges_from_valleys() {
        let seed = (crate::terrain::compose_seed(1, 0) & u32::MAX as u64) | (5u64 << 32);
        let mut source = island();
        let width = WORLD_SIZE as usize + 1;
        for y in 0..width {
            for x in 189..=195 {
                source[y * width + x] = fx!("0.25");
            }
        }
        let terrain = form(seed, &source);
        let sea = crate::terrain::SEA + seed_bias(seed).sea_shift;
        for (&before, &after) in source.iter().zip(&terrain) {
            if before <= sea {
                assert_eq!(before, after);
            }
        }
        let interior: Vec<_> = (110..150)
            .flat_map(|y| (110..150).map(move |x| y * width + x))
            .map(|i| crate::surface::elevation(terrain[i], Fx::ONE))
            .collect();
        let low = interior.iter().min().unwrap();
        let high = interior.iter().max().unwrap();
        assert!(
            high - low > fx!("0.2"),
            "uniform source must acquire drainage relief"
        );
        assert!(terrain.iter().all(|h| *h >= Fx::ZERO && *h <= Fx::ONE));
    }

    #[test]
    fn independent_erosion_runs_are_identical_and_seeded() {
        let source = island();
        let seed = (crate::terrain::compose_seed(1, 0) & u32::MAX as u64) | (5u64 << 32);
        let first = form(seed, &source);
        assert_eq!(first, form(seed, &source));
        assert_ne!(first, form(seed ^ 1, &source));
    }
}
