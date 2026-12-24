//! From plan to ground: uplift along the ranges, erosion, then the landforms
//! that erosion alone does not make.

use super::crew::Crew;
use super::erosion::{Q, Terms, erode, q, unq};
use super::grid::*;
use super::layout::{Layout, Rampart};
use super::noise::{Noise, hump, smoothstep};
use super::theatre::{Country, Dice, On};
use crate::fx;
use crate::math::{Fx, V2};

/// A drop per tile that nobody can climb.
pub const CLIFF: Fx = fx!("0.55");

pub struct Relief {
    pub z: Vec<Fx>,
    pub cones: Vec<usize>,
    /// Tiles to the nearest seat.
    pub town: Vec<Fx>,
}

struct Uplift {
    /// Per barrier, at full strength one.
    ranges: Vec<Option<Vec<Fx>>>,
    /// Swells of the plains.
    swell: Vec<Fx>,
    /// Valley floors, fens and town sites stay quiet.
    calm: Vec<Fx>,
}

struct Rock {
    base: Vec<Fx>,
    wear: Vec<Fx>,
    talus: Vec<Fx>,
    held: Vec<Option<Fx>>,
}

fn fields(l: &Layout, freq: Fx, salt: u32, octaves: u32) -> Noise {
    Noise::new(freq, l.seed.wrapping_add(salt), octaves)
}

fn gate_shade(l: &Layout, k: usize) -> Vec<(Fx, Fx, Fx)> {
    let r = &l.ramparts[k];
    l.gates
        .iter()
        .filter(|g| g.on == On::Barrier(k))
        .enumerate()
        .map(|(n, g)| {
            let lean = if n % 2 == 0 { fx!("0.28") } else { fx!("-0.28") };
            (r.along[g.cell], lean, Fx::from_num(g.opening.width()) * fx!("1.05") + fx!("4.5"))
        })
        .collect()
}

fn uplift(crew: Crew, l: &Layout, town: &[Fx]) -> Uplift {
    let fold = fields(l, fx!("0.045"), 21, 3);
    let folds: Vec<Fx> = crew.grid(SIDE, |x, y| fx!("0.62") + fx!("0.55") * fold.at(spot(x, y)).abs());
    let ranges = l
        .ramparts
        .iter()
        .enumerate()
        .map(|(k, r)| {
            if !r.is_range() {
                return None;
            }
            let (girth, saddle) = (fields(l, fx!("0.02"), 200 + k as u32, 2), fields(l, fx!("0.03"), 231 + k as u32, 2));
            let gates = gate_shade(l, k);
            Some(crew.grid(SIDE, |x, y| {
                let i = y * SIDE + x;
                if r.off(i) > r.plan.width * 2 {
                    return Fx::ZERO;
                }
                let s = r.along[i];
                let width = r.plan.width * (Fx::ONE + fx!("0.38") * girth.xy(s, fx!("7")));
                let mut u = hump(r.off(i) / (width * fx!("1.25"))) * (fx!("0.8") + fx!("0.4") * saddle.xy(s, fx!("3"))) * folds[i] * r.plan.lift;
                for (at, lean, reach) in &gates {
                    let t = (s - *at - *lean * r.side[i]).abs() / *reach;
                    u *= Fx::ONE - fx!("0.96") * smoothstep(fx!("1.4"), fx!("0.6"), t);
                }
                u.max(Fx::ZERO)
            }))
        })
        .collect();
    let roll = fields(l, fx!("0.02"), 44, 3);
    let swell = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        fx!("0.004") + fx!("0.02") * roll.at(spot(x, y)).clamp(Fx::ZERO, Fx::ONE) * smoothstep(fx!("8"), fx!("30"), l.shore[i])
    });
    let calm = crew.grid(SIDE, |x, y| {
        let i = y * SIDE + x;
        let mut c = Fx::ONE;
        for course in &l.courses {
            c *= Fx::ONE - fx!("0.93") * smoothstep(fx!("18"), fx!("9"), course.off(i));
        }
        for r in l.regions.iter().filter(|r| r.country == Country::Marsh) {
            c *= Fx::ONE - fx!("0.9") * r.share[i];
        }
        c * (Fx::ONE - fx!("0.9") * smoothstep(fx!("22"), fx!("13"), town[i]))
    });
    Uplift { ranges, swell, calm }
}

fn rock(crew: Crew, l: &Layout) -> Rock {
    let dry: Vec<bool> = l.sea.iter().map(|s| !s).collect();
    let deep = distance(crew, &dry);
    let (roll, bump, hard, scree) =
        (fields(l, fx!("0.022"), 60, 3), fields(l, fx!("0.07"), 61, 3), fields(l, fx!("0.03"), 41, 3), fields(l, fx!("0.02"), 43, 3));
    let cells = crew.grid(SIDE, |x, y| {
        let (i, p) = (y * SIDE + x, spot(x, y));
        let mut base = if l.sea[i] {
            fx!("-0.05") - fx!("1.2") * smoothstep(Fx::ZERO, fx!("30"), deep.at(i))
        } else {
            let (shore, high) = (l.shore[i], l.rise[i]);
            fx!("0.12")
                + fx!("0.0099") * shore.min(fx!("70"))
                + high
                + (fx!("0.16") + high / 10) * roll.at(p) * smoothstep(fx!("2"), fx!("14"), shore)
                + bump.at(p) * smoothstep(fx!("2"), fx!("10"), shore) / 10
        };
        if !l.sea[i] {
            for c in &l.courses {
                let off = c.off(i);
                if off < 60 {
                    let bank = (off - fx!("14")).max(Fx::ZERO) * fx!("0.16");
                    base = base.min(c.level[i] + fx!("0.03") + fx!("0.012") * off + bank);
                }
            }
        }
        let mut wear = fx!("0.055") * (Fx::ONE + fx!("0.55") * hard.at(p)) * l.soft[i];
        for r in l.regions.iter().filter(|r| r.country == Country::LavaField) {
            wear *= Fx::ONE - fx!("0.6") * r.share[i];
        }
        let talus = fx!("0.50") + fx!("0.24") * smoothstep(fx!("-0.5"), fx!("0.5"), scree.at(p));
        let held = if l.sea[i] {
            Some(base)
        } else if l.lake[i] {
            Some(l.lake_level[i])
        } else if l.river[i] {
            Some(l.river_level(i))
        } else {
            None
        };
        (base, wear, talus, held)
    });
    Rock {
        base: cells.iter().map(|c| c.0).collect(),
        wear: cells.iter().map(|c| c.1).collect(),
        talus: cells.iter().map(|c| c.2).collect(),
        held: cells.iter().map(|c| c.3).collect(),
    }
}

/// The full lattice sampled every `stride` cells.
fn thin(stride: usize) -> impl Fn(usize) -> usize {
    let side = SIDE / stride;
    move |k| (k / side * stride + stride / 2) * SIDE + k % side * stride + stride / 2
}

fn total(u: &Uplift, scale: &[Fx], i: usize) -> Fx {
    let mut sum = u.swell[i];
    for (range, k) in u.ranges.iter().zip(scale) {
        if let Some(range) = range {
            sum += range[i] * *k;
        }
    }
    sum * u.calm[i]
}

fn terms(l: &Layout, r: &Rock, u: &Uplift, scale: &[Fx], stride: usize) -> Terms {
    let side = SIDE / stride;
    let full = thin(stride);
    let n = side * side;
    let lift: Vec<Fx> = (0..n).map(|k| total(u, scale, full(k))).collect();
    let rim = |k: usize| k < side || k >= n - side || k.is_multiple_of(side) || k % side == side - 1;
    Terms {
        side,
        cell: stride as i32,
        outlet: (0..n).map(|k| rim(k) && lift[k] < fx!("0.03")).collect(),
        uplift: lift.into_iter().map(q).collect(),
        wear: (0..n).map(|k| q(r.wear[full(k)])).collect(),
        talus: (0..n).map(|k| q(r.talus[full(k)] * if stride == 1 { fx!("1.12") } else { Fx::ONE })).collect(),
        held: (0..n).map(|k| r.held[full(k)].map(q)).collect(),
        creep: if stride == 1 { 29_500 } else { 23_000 },
        seed: l.seed.wrapping_add(stride as u32),
    }
}

/// Height at a point of the full lattice, read off a coarser one.
fn read(z: &[Q], stride: usize, at: V2) -> Fx {
    let side = SIDE / stride;
    let half = Fx::from_num(stride) / 2;
    let last = Fx::from_num(side - 1);
    let u = ((at.x - half) / stride as i64).clamp(Fx::ZERO, last);
    let v = ((at.y - half) / stride as i64).clamp(Fx::ZERO, last);
    let (x, y) = (u.floor().to_num::<usize>().min(side - 2), v.floor().to_num::<usize>().min(side - 2));
    let (fu, fv) = (u - Fx::from_num(x), v - Fx::from_num(y));
    let h = |dx: usize, dy: usize| unq(z[(y + dy) * side + x + dx]);
    let top = h(0, 0) + (h(1, 0) - h(0, 0)) * fu;
    let low = h(0, 1) + (h(1, 1) - h(0, 1)) * fu;
    top + (low - top) * fv
}

fn percentile(mut values: Vec<Fx>, percent: usize) -> Fx {
    let k = (values.len() * percent / 100).min(values.len() - 1);
    *values.select_nth_unstable(k).1
}

/// Cells on the crest of one range, clear of gates and of other ranges.
fn crest(l: &Layout, k: usize) -> Vec<usize> {
    let r = &l.ramparts[k];
    let gates = gate_shade(l, k);
    let clear = |i: usize| {
        gates.iter().all(|(at, lean, reach)| (r.along[i] - *at - *lean * r.side[i]).abs() > *reach * fx!("1.2"))
            && l.ramparts.iter().enumerate().all(|(o, other)| o == k || !other.is_range() || other.off(i) > other.plan.width * fx!("1.1"))
    };
    (0..CELLS).filter(|&i| r.off(i) < 5 && r.runs(i) && in_play(i, 0) && !l.sea[i] && clear(i)).collect()
}

fn target(l: &Layout, r: &Rampart) -> Fx {
    l.plan.crest * (fx!("0.35") + fx!("0.65") * r.plan.lift)
}

const COARSE_ROUNDS: usize = 28;
const MIDDLE_ROUNDS: usize = 16;
const FINE_ROUNDS: usize = 6;

pub fn raise(crew: Crew, l: &Layout, dice: &mut Dice) -> Relief {
    let town = near_any(crew, &l.seating.seats);
    let quiet: Vec<Fx> = {
        let hub = near_any(crew, &[l.seating.city]);
        town.iter().zip(&hub).map(|(a, b)| (*a).min(*b + fx!("4"))).collect()
    };
    let u = uplift(crew, l, &quiet);
    let r = rock(crew, l);
    let crests: Vec<Vec<usize>> = (0..l.ramparts.len()).map(|k| if l.ramparts[k].is_range() { crest(l, k) } else { Vec::new() }).collect();

    // How hard each range must be pushed depends on everything around it, so
    // measure it on the coarse lattice and correct.
    let mut scale = vec![fx!("0.17"); l.ramparts.len()];
    let quarter = SIDE / 4;
    let start: Vec<Q> = { let full = thin(4); (0..quarter * quarter).map(|k| q(r.base[full(k)])).collect() };
    let mut coarse = start.clone();
    for attempt in 0..3 {
        coarse.copy_from_slice(&start);
        erode(&mut coarse, &terms(l, &r, &u, &scale, 4), COARSE_ROUNDS);
        if attempt == 2 {
            break;
        }
        for (k, cells) in crests.iter().enumerate() {
            if cells.len() < 30 {
                continue;
            }
            let height = |i: usize| { let (x, y) = xy(i); read(&coarse, 4, V2::new(Fx::from_num(x), Fx::from_num(y))) };
            let above = percentile(cells.iter().map(|&i| height(i) - r.base[i]).collect(), 88);
            let floor = percentile(cells.iter().map(|&i| r.base[i]).collect(), 50);
            let want = (target(l, &l.ramparts[k]) - floor).max(Fx::ONE);
            scale[k] *= (want / above.max(fx!("0.1"))).clamp(fx!("0.25"), fx!("4"));
        }
    }
    let half = SIDE / 2;
    let jog = (fields(l, fx!("0.085"), 65, 3), fields(l, fx!("0.085"), 66, 3));
    let shaken = |p: V2, x: Fx, y: Fx, by: Fx| V2::new(x + jog.0.at(p) * by, y + jog.1.at(p) * by);
    let mut medium = crew.grid(half, |x, y| {
        let p = spot(x * 2 + 1, y * 2 + 1);
        q(read(&coarse, 4, shaken(p, Fx::from_num(x * 2 + 1), Fx::from_num(y * 2 + 1), fx!("4"))))
    });
    erode(&mut medium, &terms(l, &r, &u, &scale, 2), MIDDLE_ROUNDS);

    let grain = fields(l, fx!("0.14"), 62, 3);
    let mut fine = crew.grid(SIDE, |x, y| {
        let (i, p) = (y * SIDE + x, spot(x, y));
        let calm = Fx::ONE - fx!("0.9") * smoothstep(fx!("22"), fx!("13"), quiet[i]);
        let z = read(&medium, 2, shaken(p, Fx::from_num(x), Fx::from_num(y), fx!("3.0")));
        q(z + grain.at(p) * smoothstep(fx!("3"), fx!("10"), l.shore[i]) * calm / 20)
    });
    erode(&mut fine, &terms(l, &r, &u, &scale, 1), FINE_ROUNDS);
    let mut z: Vec<Fx> = fine.into_iter().map(unq).collect();

    finish_crests(crew, l, &r, &crests, &mut z);
    let mut relief = Relief { z, cones: Vec::new(), town };
    landforms(crew, l, &quiet, &mut relief, dice);
    relief
}

pub fn near_any(crew: Crew, cells: &[usize]) -> Vec<Fx> {
    let places: Vec<V2> = cells.iter().map(|&c| place(c)).collect();
    crew.grid(SIDE, |x, y| {
        let p = spot(x, y);
        places.iter().map(|s| s.sub(p).len2()).min().map_or(fx!("999"), crate::math::fx_sqrt)
    })
}

/// Bring each range to its height, then round off whatever still sticks out
/// and break the tops into ridges.
fn finish_crests(crew: Crew, l: &Layout, r: &Rock, crests: &[Vec<usize>], z: &mut [Fx]) {
    let gains: Vec<Option<Fx>> = crests
        .iter()
        .enumerate()
        .map(|(k, cells)| {
            if cells.len() < 30 {
                return None;
            }
            let above = percentile(cells.iter().map(|&i| z[i] - r.base[i]).collect(), 88);
            let floor = percentile(cells.iter().map(|&i| r.base[i]).collect(), 50);
            let want = (target(l, &l.ramparts[k]) - floor).max(Fx::ONE);
            Some((want / above.max(fx!("0.1"))).clamp(fx!("0.8"), fx!("1.45")))
        })
        .collect();
    let ridge = fields(l, fx!("0.075"), 69, 3);
    let top = l.plan.crest * fx!("1.04");
    crew.rows(z, SIDE, |y, row| {
        for (x, z) in row.iter_mut().enumerate() {
            let i = y * SIDE + x;
            if l.water(i) {
                continue;
            }
            for (rampart, gain) in l.ramparts.iter().zip(&gains) {
                if let Some(gain) = gain {
                    let near = smoothstep(fx!("1.3"), fx!("0.5"), rampart.off(i) / rampart.plan.width);
                    *z += (*z - r.base[i]).max(Fx::ZERO) * (*gain - Fx::ONE) * near;
                }
            }
            if *z > top {
                *z = top + (*z - top) / (Fx::ONE + (*z - top) * fx!("0.55"));
            }
            let rough = smoothstep(top - fx!("1.6"), top + fx!("0.6"), *z);
            if rough > Fx::ZERO {
                *z += rough * (fx!("0.5") - ridge.at(spot(x, y)).abs() * fx!("3.25"));
            }
        }
    });
}

fn landforms(crew: Crew, l: &Layout, quiet: &[Fx], relief: &mut Relief, dice: &mut Dice) {
    let z = &mut relief.z;
    let (ripple, mesa) = (fields(l, fx!("0.045"), 91, 2), fields(l, fx!("0.019"), 93, 4));
    let dip = l.wind.scale(fx!("17"));
    let far_wall = |i: usize| l.ramparts.iter().map(|r| r.off(i)).min().unwrap_or(fx!("99"));
    let far_river = |i: usize| l.courses.iter().map(|c| c.off(i)).min().unwrap_or(fx!("99"));
    crew.rows(z, SIDE, |y, row| {
        for (x, z) in row.iter_mut().enumerate() {
            let (i, p) = (y * SIDE + x, spot(x, y));
            if l.water(i) {
                continue;
            }
            let mut plain = Fx::ONE;
            for r in l.regions.iter().filter(|r| r.share[i] > Fx::ZERO) {
                plain -= r.share[i];
                match r.country {
                    Country::LavaField => *z += fx!("0.38") * smoothstep(fx!("0.35"), fx!("0.6"), r.share[i]),
                    Country::SandSea => {
                        // Dunes lie across the wind.
                        let (a, b) = (p.x * l.wind.x + p.y * l.wind.y, p.y * l.wind.x - p.x * l.wind.y);
                        let crest = Fx::ONE - ripple.xy(a * fx!("2.3"), b * fx!("0.7")).abs() * fx!("2.2");
                        *z += r.share[i] * crest.clamp(Fx::ZERO, Fx::ONE) * fx!("0.34");
                    }
                    Country::Marsh | Country::Cones => {}
                }
            }
            let table = smoothstep(Fx::ONE, fx!("1.7"), l.rise[i]);
            if table > Fx::ZERO && quiet[i] > 19 {
                *z += table
                    * smoothstep(fx!("12"), fx!("24"), l.shore[i])
                    // Sheer on one side only: the other dips back into the plain.
                    * smoothstep(fx!("0.34"), fx!("0.54"), mesa.at(p))
                    * smoothstep(fx!("0.10"), fx!("0.60"), mesa.at(p.add(dip)))
                    * smoothstep(fx!("16"), fx!("26"), far_wall(i))
                    * smoothstep(fx!("9"), fx!("15"), far_river(i))
                    * plain.max(Fx::ZERO)
                    * fx!("0.85");
            }
        }
    });

    for r in &l.regions {
        let count = match r.country {
            Country::LavaField => 6,
            Country::Cones => 4,
            Country::Marsh | Country::SandSea => continue,
        };
        let inside: Vec<usize> = (0..CELLS).filter(|&i| r.share[i] > fx!("0.5") && in_play(i, 6) && !l.water(i) && quiet[i] > 20).collect();
        for _ in 0..count {
            if inside.is_empty() {
                break;
            }
            let at = inside[dice.below(inside.len())];
            let clear = l.gates.iter().all(|g| gap2(g.cell, at) > 18 * 18) && relief.cones.iter().all(|c| gap2(*c, at) > 81);
            if !clear {
                continue;
            }
            let (radius, height) = (dice.between(fx!("4"), fx!("7")), dice.between(Fx::ONE, fx!("1.9")));
            for (j, d2) in disc(at, 9) {
                if !l.water(j) {
                    let d = root(d2) / radius;
                    z[j] += height * (Fx::ONE - d).max(Fx::ZERO) - height * fx!("0.6") * (Fx::ONE - d * 3).max(Fx::ZERO);
                }
            }
            relief.cones.push(at);
        }
    }

    for (k, &seat) in l.seating.seats.iter().chain([&l.seating.city]).enumerate() {
        let hub = k == l.seating.seats.len();
        let around: Vec<usize> = disc(seat, 11).map(|(j, _)| j).filter(|&j| !l.water(j)).collect();
        let level = percentile(around.iter().map(|&j| z[j]).collect(), 50) + if hub { fx!("0.5") } else { Fx::ZERO };
        let (flat, edge) = if hub { (fx!("13"), fx!("20")) } else { (fx!("12"), fx!("20")) };
        for (j, d2) in disc(seat, 20) {
            if !l.water(j) {
                let shelf = smoothstep(edge, flat, root(d2));
                let over = z[j] - level;
                z[j] -= over * if hub { fx!("0.85") } else { fx!("0.7") } * shelf;
            }
        }
    }
}
