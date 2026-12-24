//! Rain from the sea wind, and where it runs once it has fallen.

use super::brooks::{self, Brooks, ChannelKind};
use super::crew::Crew;
use super::erosion::{drain, q};
use super::grid::*;
use super::layout::Layout;
use super::noise::Noise;
use super::passes::Terrain;
use crate::fx;
use crate::math::{Fx, V2};

pub struct Climate {
    pub rain: Vec<Fx>,
    pub slope: Vec<Fx>,
    /// Fall of the ground, smoothed over a few tiles.
    pub tilt: Vec<V2>,
    pub brooks: Brooks,
    /// Tiles to a river or a sweet lake.
    pub fresh: Vec<Fx>,
    /// Height above the nearest river or lake.
    pub above: Vec<Fx>,
    pub damp: Vec<bool>,
    pub floodplain: Vec<bool>,
}

fn tilt(crew: Crew, z: &[Fx]) -> Vec<V2> {
    crew.grid(SIDE, |x, y| {
        let at = |x: usize, y: usize| z[y * SIDE + x];
        let (l, r) = (x.saturating_sub(1), (x + 1).min(SIDE - 1));
        let (u, d) = (y.saturating_sub(1), (y + 1).min(SIDE - 1));
        V2::new((at(r, y) - at(l, y)) / 2, (at(x, d) - at(x, u)) / 2)
    })
}

impl Climate {
    pub fn stream(&self, i: usize) -> bool {
        self.brooks.kind[i] == ChannelKind::Stream
    }

    pub fn wadi(&self, i: usize) -> bool {
        self.brooks.kind[i] == ChannelKind::Wadi
    }
}

pub fn weather(crew: Crew, l: &Layout, t: &mut Terrain, town: &[Fx]) -> Climate {
    let noise = |freq: Fx, salt: u32, octaves: u32| Noise::new(freq, l.seed.wrapping_add(salt), octaves);
    let z = &t.z;
    let dry_z: Vec<Fx> = z.iter().map(|h| (*h).max(Fx::ZERO)).collect();
    let broad = blur(crew, &dry_z, 4, 3);
    let face = tilt(crew, &broad);
    let patchy = noise(fx!("0.02"), 71, 4);
    let inland = if l.plan.coast.is_some() { l.plan.drying * fx!("1.6") } else { l.plan.drying };
    let rain = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let upwind = |far: i64| {
            let at = |v: usize, w: Fx| (Fx::from_num(v) - w * far).clamp(Fx::ZERO, Fx::from_num(SIDE - 1)).to_num::<usize>();
            at(y, l.wind.y) * SIDE + at(x, l.wind.x)
        };
        let (mut shadow, mut crossed) = (Fx::ZERO, 0i64);
        for k in 1..42 {
            shadow = shadow.max(broad[upwind(k * 4)] - broad[i] - fx!("0.07") * k);
            crossed += i64::from(!l.sea[upwind(k * 8)]) * 8;
        }
        let climb = (face[i].x * l.wind.x + face[i].y * l.wind.y).clamp(fx!("-0.03"), fx!("0.22"));
        let v = l.plan.rain - inland * crossed + climb * fx!("0.9") + broad[i].min(fx!("6")) * fx!("0.035")
            - shadow.min(fx!("3.8")) * fx!("0.095")
            + patchy.at(spot(x, y)) * fx!("0.06");
        v.clamp(fx!("0.03"), Fx::ONE)
    });

    let level: Vec<Fx> = (0..CELLS).map(|i| if l.lake[i] { l.lake_level[i] } else if l.river[i] { l.river_level(i) } else { Fx::ZERO }).collect();
    // Towns stand on a rise as far as the water is concerned.
    let bed: Vec<i32> = (0..CELLS)
        .map(|i| q(if l.sea[i] { fx!("-1") } else if l.lake[i] || l.river[i] { level[i] - fx!("0.05") } else { z[i] + (fx!("10") - town[i]).max(Fx::ZERO) / 3 }))
        .collect();
    let grain = noise(fx!("0.09"), 70, 4);
    let rough: Vec<i32> = crew.grid(SIDE, |x, y| {
        let v = (fx!("0.5") + grain.at(spot(x, y))).clamp(Fx::ZERO, Fx::ONE);
        q(fx!("0.001") + fx!("0.05") * v * v)
    });
    let rim = |i: usize| { let (x, y) = xy(i); x == 0 || y == 0 || x == SIDE - 1 || y == SIDE - 1 };
    let flow = drain(SIDE, &bed, |i| l.water(i) || rim(i), |i| rough[i], l.seed.wrapping_add(9));
    let brooks = brooks::run(l, flow, &rain, &t.walkable, &mut t.z, &level);
    let z = &t.z;
    let slope = drop(crew, z);
    let stream: Vec<bool> = brooks.kind.iter().map(|k| *k == ChannelKind::Stream).collect();

    let sweet: Vec<bool> = (0..CELLS).map(|i| l.river[i] || (l.lake[i] && !l.salt[i])).collect();
    let any: Vec<bool> = (0..CELLS).map(|i| l.river[i] || l.lake[i]).collect();
    let (to_sweet, to_any, to_stream) = (distance(crew, &sweet), distance(crew, &any), distance(crew, &stream));
    let has_any = any.contains(&true);
    let fresh = crew.grid(SIDE, |x, y| to_sweet.at(y * SIDE + x));
    let above: Vec<Fx> = (0..CELLS).map(|i| if has_any { z[i] - level[to_any.to[i] as usize] } else { fx!("9") }).collect();
    let reach = noise(fx!("0.028"), 72, 3);
    let wet = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        // Some reaches flood wide, others hardly leave the banks.
        let wide = (Fx::ONE + reach.at(spot(x, y)) * fx!("1.1")).clamp(fx!("0.25"), fx!("2"));
        let bank = above[i] < fx!("0.34") && fresh[i] < (fx!("4") + rain[i] * 5) * wide;
        let brook = to_stream.at(i) < fx!("0.8") + rain[i] * 3;
        let damp = (bank || brook) && slope[i] < fx!("0.16");
        (damp, above[i] < fx!("0.62") && fresh[i] < fx!("15") * wide && slope[i] < fx!("0.14"))
    });
    Climate {
        slope,
        tilt: tilt(crew, &blur(crew, z, 1, 2)),
        brooks,
        fresh,
        above,
        damp: wet.iter().map(|w| w.0).collect(),
        floodplain: wet.iter().map(|w| w.1).collect(),
        rain,
    }
}
