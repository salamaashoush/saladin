//! Provinces and the stands of cover inside them. Every patch answers to the
//! lie of its ground, so nothing covers a wide stretch unbroken.

use super::climate::Climate;
use super::cover::*;
use super::crew::Crew;
use super::grid::*;
use super::layout::Layout;
use super::noise::{Noise, stand};
use super::passes::Terrain;
use super::relief::CLIFF;
use super::theatre::{Country, Dice};
use crate::fx;
use crate::math::{Fx, V2, fx_sqrt};

pub struct Mosaic {
    /// Country near enough to people or a river for a farm to stand in.
    pub settled: Vec<bool>,
    pub cover: Vec<Cover>,
    pub province: Vec<u16>,
    pub kinds: Vec<usize>,
    pub anchors: Vec<usize>,
}

const SPACING: i32 = 54;

/// Replace each value by the share of cells below it, so weights in the tables
/// are shares of ground whatever the noise looks like.
fn ranked(crew: Crew, field: &[Fx]) -> Vec<Fx> {
    const BINS: usize = 4096;
    let (lo, hi) = field.iter().fold((Fx::MAX, Fx::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let span = (hi - lo).max(fx!("0.0001"));
    let bin = |v: Fx| ((v - lo) / span * (BINS as i64 - 1)).to_num::<usize>();
    let mut count = vec![0u32; BINS + 1];
    for v in field {
        count[bin(*v) + 1] += 1;
    }
    for k in 1..=BINS {
        count[k] += count[k - 1];
    }
    let share: Vec<Fx> = count.iter().map(|c| Fx::from_num(*c) / field.len() as i64).collect();
    crew.grid(SIDE, |x, y| {
        let v = field[y * SIDE + x];
        let b = bin(v);
        let inside = (v - lo) / span * (BINS as i64 - 1) - Fx::from_num(b);
        (share[b] + (share[b + 1] - share[b]) * inside).min(fx!("0.9999"))
    })
}

fn provinces(crew: Crew, l: &Layout, t: &Terrain, dice: &mut Dice) -> (Vec<usize>, Vec<u16>) {
    let mut cells: Vec<usize> = (0..CELLS).filter(|&i| !l.sea[i] && !l.lake[i]).step_by(5).collect();
    dice.shuffle(&mut cells);
    let mut anchors: Vec<usize> = Vec::new();
    for i in cells {
        if anchors.iter().all(|&a| gap2(a, i) > SPACING * SPACING) {
            anchors.push(i);
        }
    }
    let bend = (Noise::new(fx!("0.045"), l.seed.wrapping_add(73), 4), Noise::new(fx!("0.045"), l.seed.wrapping_add(74), 4));
    let places: Vec<V2> = anchors.iter().map(|&a| place(a)).collect();
    let face = |i: usize| {
        let f = t.faces[i];
        if f != 0 && t.face_sizes[f as usize] >= 60 { f } else { 0 }
    };
    let homes: Vec<u32> = anchors.iter().map(|&a| face(a)).collect();
    let id = crew.grid(SIDE, |x, y| {
        let p = spot(x, y);
        let q = V2::new(p.x + bend.0.at(p) * 30, p.y + bend.1.at(p) * 30);
        let own = face(y * SIDE + x);
        let mut best = (Fx::MAX, 0u16);
        for (k, a) in places.iter().enumerate() {
            let d2 = a.sub(q).len2();
            if d2 > 130 * 130 || (best.0 < 130 && d2 >= best.0 * best.0) {
                continue;
            }
            // A province never spills over a barrier.
            let wall = if homes[k] != 0 && own != 0 && homes[k] != own { 70 } else { 0 };
            best = best.min((fx_sqrt(d2) + Fx::from_num(wall), k as u16));
        }
        best.1
    });
    (anchors, id)
}

fn choose_kinds(l: &Layout, t: &Terrain, c: &Climate, id: &[u16], count: usize, dice: &mut Dice) -> Vec<usize> {
    let mut cells: Vec<Vec<usize>> = vec![Vec::new(); count];
    for i in (0..CELLS).filter(|&i| !l.water(i)) {
        cells[id[i] as usize].push(i);
    }
    let mut used = [0i64; KINDS.len()];
    let coastal = l.plan.has_sea();
    cells
        .into_iter()
        .map(|own| {
            if own.len() < 30 {
                return PLAIN_STEPPE;
            }
            let middle = |f: &dyn Fn(usize) -> Fx| {
                let mut v: Vec<Fx> = own.iter().map(|&i| f(i)).collect();
                let k = v.len() / 2;
                *v.select_nth_unstable(k).1
            };
            let share = |f: &dyn Fn(usize) -> bool| own.iter().filter(|&&i| f(i)).count() * 100 / own.len();
            let (rain, height) = (middle(&|i| c.rain[i]), middle(&|i| t.z[i]));
            let river = share(&|i| c.fresh[i] < 9) > 28;
            let coast = coastal && share(&|i| l.shore[i] < 16) > 30;
            let best = KINDS
                .iter()
                .enumerate()
                .filter(|(_, k)| (k.rain.0..=k.rain.1).contains(&rain) && (k.height.0..=k.height.1).contains(&height))
                .filter_map(|(n, k)| {
                    let welcome = match k.beside {
                        Beside::Anything => Fx::ZERO,
                        Beside::River if river => fx!("1.5"),
                        Beside::Coast if coast => fx!("0.8"),
                        _ => return None,
                    };
                    Some((Fx::from_num(used[n]) - welcome + dice.up_to(fx!("0.9")), n))
                })
                .min();
            let kind = best.map_or(if rain < fx!("0.4") { DRY_HILLS } else { HIGH_PASTURE }, |b| b.1);
            used[kind] += 1;
            kind
        })
        .collect()
}

pub fn lie(c: &Climate, i: usize) -> Lie {
    let s = c.slope[i];
    if c.damp[i] {
        Lie::Wet
    } else if s > fx!("0.40") {
        Lie::Steep
    } else if s < fx!("0.075") {
        Lie::Flat
    } else if s < fx!("0.17") {
        Lie::Gentle
    } else if c.tilt[i].y < Fx::ZERO {
        Lie::Shady
    } else {
        Lie::Sunny
    }
}

pub fn cover(crew: Crew, l: &Layout, t: &Terrain, c: &Climate, dice: &mut Dice) -> Mosaic {
    let noise = |freq: Fx, salt: u32, octaves: u32| Noise::new(freq, l.seed.wrapping_add(salt), octaves);
    let (anchors, province) = provinces(crew, l, t, dice);
    let kinds = choose_kinds(l, t, c, &province, anchors.len(), dice);

    let slow = noise(fx!("0.021"), 81, 3);
    let slow = ranked(crew, &crew.grid(SIDE, |x, y| slow.at(spot(x, y))));
    let (a, b, d, e) = (noise(fx!("0.09"), 75, 4), noise(fx!("0.09"), 76, 4), noise(fx!("0.12"), 77, 4), noise(fx!("0.12"), 78, 4));
    let patch = |cell: Fx, warp: (Noise, Noise, Fx), salt: u32, keep: Fx| {
        ranked(crew, &crew.grid(SIDE, |x, y| {
            let p = spot(x, y);
            let q = V2::new(p.x + warp.0.at(p) * warp.2, p.y + warp.1.at(p) * warp.2);
            let h = Fx::from_num(stand(q, cell, l.seed.wrapping_add(salt)) >> 16) / 65536;
            slow[y * SIDE + x] * keep + h * (Fx::ONE - keep)
        }))
    };
    let large = patch(fx!("19"), (a, b, fx!("5")), 100, fx!("0.72"));
    let small = patch(fx!("12"), (d, e, fx!("2")), 105, fx!("0.62"));

    let drawn = |i: usize| {
        l.regions.iter().filter(|r| r.share[i] > fx!("0.5")).find_map(|r| match r.country {
            Country::LavaField => Some(LAVA),
            Country::SandSea => Some(DUNES),
            Country::Marsh => (c.slope[i] < fx!("0.25") && (c.damp[i] || c.above[i] < fx!("0.7"))).then_some(FEN),
            Country::Cones => None,
        })
    };
    let (thicket, frost, sand) = (noise(fx!("0.055"), 79, 4), noise(fx!("0.05"), 82, 3), noise(fx!("0.05"), 80, 4));
    let salted = distance(crew, &l.salt);
    let sweet: Vec<bool> = (0..CELLS).map(|i| l.lake[i] && !l.salt[i]).collect();
    let pool = distance(crew, &sweet);
    let dry: Vec<bool> = l.sea.iter().map(|s| !s).collect();
    let offshore = distance(crew, &dry);
    let (shelf, bank) = (noise(fx!("0.04"), 85, 4), noise(fx!("0.05"), 86, 3));
    let beachy = l.plan.has_sea();
    // Only the crowns of the highest mountains keep their snow.
    let snow = {
        let mut heights: Vec<Fx> = (0..CELLS).filter(|&i| !l.water(i)).map(|i| t.z[i]).collect();
        let k = heights.len() * 988 / 1000;
        (*heights.select_nth_unstable(k).1).max(fx!("8.4"))
    };
    let mut cover = crew.grid(SIDE, |x, y| {
        let (i, p) = (y * SIDE + x, spot(x, y));
        if l.sea[i] {
            let off = offshore.at(i);
            let bar = bank.at(p);
            return if off > 12 && bar > fx!("0.95") {
                Cover::Reef
            } else if off > fx!("8") + shelf.at(p) * 4 && bar < fx!("0.74") {
                Cover::Deep
            } else {
                Cover::Shoal
            };
        }
        if l.lake[i] {
            return if l.salt[i] { Cover::Brine } else { Cover::Lake };
        }
        if l.river[i] {
            return if t.ford[i] { Cover::Ford } else { Cover::River };
        }
        let (s, z, rain) = (c.slope[i], t.z[i], c.rain[i]);
        if !t.walkable[i] {
            return Cover::Cliff;
        }
        if c.wadi(i) {
            return Cover::Wadi;
        }
        if c.stream(i) {
            return Cover::Stream;
        }
        let kind = drawn(i).unwrap_or(kinds[province[i] as usize]);
        let how = lie(c, i);
        let mix = KINDS[kind].mix[how as usize];
        let mut v = draw(mix, large[i]);
        if matches!(v.family(), Family::Field) {
            v = draw(mix, small[i]);
        }
        let tn = thicket.at(p);
        if matches!(how, Lie::Flat | Lie::Gentle) {
            if rain > fx!("0.36") && tn > fx!("0.62") {
                v = Cover::Oak;
            } else if rain > fx!("0.24") && rain <= fx!("0.36") && tn > fx!("0.68") {
                v = Cover::Maquis;
            }
        }
        if c.floodplain[i] && kind != FEN && how == Lie::Flat {
            // Silt is farmed wherever the river leaves it.
            v = match small[i] {
                r if r < fx!("0.22") => Cover::Garden,
                r if r < fx!("0.40") => Cover::Wheat,
                r if r < fx!("0.55") => Cover::Meadow,
                r if r < fx!("0.66") => if rain < fx!("0.35") { Cover::Palm } else { Cover::Orchard },
                _ => v,
            };
        }
        if z > fx!("4.4") + tn / 2 && s < fx!("0.4") {
            v = Cover::Alpine;
        }
        let line = snow + tn / 2 + if c.tilt[i].y < Fx::ZERO { fx!("-0.35") } else { fx!("0.35") };
        if z > line && s < fx!("0.42") && frost.at(p) > fx!("-0.12") {
            v = Cover::Snow;
        } else if (z > fx!("4.7") + tn / 2 && s >= fx!("0.3") && s < fx!("0.42")) || (z > line - fx!("0.5") && s < fx!("0.46")) {
            v = Cover::Scree;
        }
        if s > CLIFF * fx!("0.86") {
            v = Cover::Rock;
        }
        if beachy && l.shore[i] < fx!("2.6") + sand.at(p) * fx!("1.6") && s < fx!("0.2") && z < fx!("0.35") {
            v = Cover::Beach;
        }
        if salted.squared[i] <= 5 && s < fx!("0.3") {
            v = Cover::SaltFlat;
        }
        if pool.squared[i] <= 4 && s < fx!("0.25") {
            v = Cover::Reeds;
        }
        v
    });
    merge_scraps(crew, &mut cover);
    Mosaic { cover, province, kinds, anchors, settled: Vec::new() }
}

/// Patches of a few cells join whatever lies next to them.
fn merge_scraps(crew: Crew, cover: &mut [Cover]) {
    let fixed = |c: Cover| matches!(c, Cover::Stream | Cover::Wadi | Cover::Beach | Cover::Cliff | Cover::Rock) || c.family() == Family::Water;
    let mut seen = vec![false; CELLS];
    let mut keep = vec![true; CELLS];
    let mut patch = Vec::new();
    for start in 0..CELLS {
        let kind = cover[start];
        if seen[start] || fixed(kind) {
            continue;
        }
        patch.clear();
        patch.push(start);
        seen[start] = true;
        let mut k = 0;
        while k < patch.len() {
            for j in beside(SIDE, patch[k]) {
                if !seen[j] && cover[j] == kind {
                    seen[j] = true;
                    patch.push(j);
                }
            }
            k += 1;
        }
        if patch.len() < if kind.family() == Family::Clay { 160 } else { 26 } {
            patch.iter().for_each(|&i| keep[i] = false);
        }
    }
    let ground: Vec<bool> = (0..CELLS).map(|i| keep[i] && !fixed(cover[i]) && cover[i] != Cover::Snow).collect();
    let near = distance(crew, &ground);
    for i in 0..CELLS {
        if !keep[i] && near.squared[i] < 400 {
            cover[i] = cover[near.to[i] as usize];
        }
    }
}
