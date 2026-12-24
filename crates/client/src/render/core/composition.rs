//! Gathers the generator's stands into a picture: a few broad tones to a
//! region, fields around homes and rivers, bare ground in patches large enough
//! to mean something. Water, shores and cliffs stay exactly where they are.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{APRON, GroundKind, TILES};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Shapes other things are fitted to.
    Fixed,
    Farmed,
    Wood,
    Bare,
    Open,
}

fn class(kind: GroundKind) -> Class {
    use GroundKind::*;
    match kind {
        Seabed | Riverbed | Ford | Stream | Wadi | Beach | Marsh | Reeds | Cliff => Class::Fixed,
        Wheat | Stubble | Fallow | Garden | Orchard | Vineyard => Class::Farmed,
        OakWood | PineWood | CedarWood | PalmGrove => Class::Wood,
        Gravel | Hammada | Clay | Chalk | Sand | Dune | Basalt | Rock | Scree | SaltFlat => Class::Bare,
        Meadow | Pasture | Steppe | DryGrass | Maquis | Garigue | BasaltTurf | Alpine | Snow => Class::Open,
    }
}

/// Tiles from a home, a river and a brook within which people till the land.
const HOME_FIELDS: f32 = 27.0;
const RIVER_FIELDS: f32 = 11.0;
const BROOK_FIELDS: f32 = 4.5;

/// How far a tile looks for its neighbours' common kind, and the fewest tiles
/// a patch of its class may have.
fn grain(class: Class) -> (isize, usize) {
    match class {
        Class::Fixed => (0, 0),
        Class::Farmed => (3, 64),
        Class::Wood => (3, 18),
        Class::Bare => (6, 110),
        Class::Open => (12, 260),
    }
}

type Stands = Vec<Option<GroundKind>>;

fn place(i: usize) -> Vec2 {
    Vec2::new((i % TILES) as f32, (i / TILES) as f32)
}

/// Tiles to the nearest tile that `is`, up to `reach`.
fn distance_to(kind: &[GroundKind], is: impl Fn(GroundKind) -> bool, reach: usize) -> Vec<f32> {
    let mut away: Vec<f32> = kind.iter().map(|k| if is(*k) { 0.0 } else { f32::MAX }).collect();
    let mut front: Vec<usize> = (0..kind.len()).filter(|i| away[*i] == 0.0).collect();
    for step in 1..=reach {
        let mut next = Vec::new();
        for i in front {
            for j in beside(i) {
                if away[j] == f32::MAX {
                    away[j] = step as f32;
                    next.push(j);
                }
            }
        }
        front = next;
    }
    away
}

fn beside(i: usize) -> impl Iterator<Item = usize> {
    let (x, z) = (i % TILES, i / TILES);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < TILES).then(|| i + 1),
        (z > 0).then(|| i - TILES),
        (z + 1 < TILES).then(|| i + TILES),
    ]
    .into_iter()
    .flatten()
}

/// Gives every tile of a class the kind most common around it. The place each
/// tile asks about wanders, so the new borders are no circles and no squares.
/// `None` tiles take part when the class is `Open`, which fills every gap.
fn gather(stands: &Stands, wanted: Class, salt: u32) -> Stands {
    let radius = grain(wanted).0;
    let n = TILES + 1;
    let counts: Vec<(GroundKind, Vec<u32>)> = GroundKind::ALL
        .into_iter()
        .filter(|kind| class(*kind) == wanted && stands.contains(&Some(*kind)))
        .map(|kind| {
            let mut sums = vec![0u32; n * n];
            for z in 0..TILES {
                let mut row = 0;
                for x in 0..TILES {
                    row += u32::from(stands[z * TILES + x] == Some(kind));
                    sums[(z + 1) * n + x + 1] = sums[z * n + x + 1] + row;
                }
            }
            (kind, sums)
        })
        .collect();
    (0..TILES * TILES)
        .map(|i| {
            let here = stands[i];
            let takes_part = here.map_or(wanted == Class::Open, |kind| class(kind) == wanted);
            if !takes_part {
                return here;
            }
            let p = place(i);
            let stray = Vec2::new(noise(p * 0.11, salt ^ 1), noise(p * 0.11, salt ^ 2)) - 0.5
                + (Vec2::new(noise(p * 0.37, salt ^ 3), noise(p * 0.37, salt ^ 4)) - 0.5) * 0.4;
            let q = p + stray * radius as f32 * 1.1;
            let most = [radius, radius * 3, TILES as isize].into_iter().find_map(|radius| {
                let hold = |v: f32, d: isize| (v.round() as isize + d).clamp(0, TILES as isize) as usize;
                let (x0, x1, z0, z1) = (hold(q.x, -radius), hold(q.x, radius + 1), hold(q.y, -radius), hold(q.y, radius + 1));
                counts
                    .iter()
                    .map(|(kind, sums)| (sums[z1 * n + x1] + sums[z0 * n + x0] - sums[z0 * n + x1] - sums[z1 * n + x0], *kind))
                    .filter(|(count, _)| *count > 0)
                    .max_by_key(|(count, kind)| (*count, std::cmp::Reverse(*kind as u8)))
            });
            most.map(|(_, kind)| kind).or(here)
        })
        .collect()
}

/// Empties patches of a class too small to read. `spared` tiles hold on to
/// the patch they belong to.
fn weed(stands: &mut Stands, wanted: Class, spared: impl Fn(usize) -> bool) {
    let fewest = grain(wanted).1;
    let mut seen = vec![false; stands.len()];
    for start in 0..stands.len() {
        let Some(kind) = stands[start] else { continue };
        if seen[start] || class(kind) != wanted {
            continue;
        }
        seen[start] = true;
        let mut patch = vec![start];
        let mut next = 0;
        while next < patch.len() {
            for j in beside(patch[next]) {
                // Plots of one farm hold together whatever grows on them, and
                // so do the trees of a wood.
                let same = match wanted {
                    Class::Farmed | Class::Wood | Class::Bare => stands[j].is_some_and(|k| class(k) == wanted),
                    _ => stands[j] == Some(kind),
                };
                if !seen[j] && same {
                    seen[j] = true;
                    patch.push(j);
                }
            }
            next += 1;
        }
        if patch.len() < fewest && !patch.iter().any(|i| spared(*i)) {
            for i in patch {
                stands[i] = None;
            }
        }
    }
}

/// `seats` are in world space.
pub fn compose(kind: &[GroundKind], water: &[GroundKind], seats: &[Vec2], salt: u32) -> Vec<GroundKind> {
    use GroundKind::{Cliff, Ford, Riverbed, Stream};
    let river = distance_to(water, |kind| matches!(kind, Riverbed | Ford), 20);
    let brook = distance_to(water, |kind| kind == Stream, 12);
    let cliff = distance_to(water, |kind| kind == Cliff, 3);
    let tilled = |i: usize| {
        let p = place(i);
        let sway = noise(p * 0.09, salt ^ 0x11) * 1.0 + 0.5;
        let home = seats.iter().map(|seat| (*seat + APRON as f32).distance(p)).fold(f32::MAX, f32::min);
        home < HOME_FIELDS * sway || river[i] < RIVER_FIELDS * sway || brook[i] < BROOK_FIELDS * sway
    };
    let mut stands: Stands = kind
        .iter()
        .enumerate()
        .map(|(i, kind)| (class(*kind) != Class::Farmed || tilled(i)).then_some(*kind))
        .collect();
    for (wanted, salt) in [(Class::Farmed, salt ^ 0x21), (Class::Wood, salt ^ 0x22), (Class::Bare, salt ^ 0x23)] {
        stands = gather(&stands, wanted, salt);
        weed(&mut stands, wanted, |i| wanted == Class::Bare && cliff[i] <= 1.0);
    }
    for round in 0..2 {
        stands = gather(&stands, Class::Open, salt ^ 0x31 ^ round);
        weed(&mut stands, Class::Open, |_| false);
    }
    gather(&stands, Class::Open, salt ^ 0x41)
        .into_iter()
        .zip(kind)
        .map(|(stand, was)| stand.unwrap_or(if class(*was) == Class::Farmed { GroundKind::Pasture } else { *was }))
        .collect()
}

/// Share of the highest ground a snow field needs under it.
const HIGH: f32 = 0.70;

/// Height the snow of a world starts at, if its generator laid any.
pub fn snow_line(kind: &[GroundKind], height: &[f32]) -> Option<f32> {
    let mut snowy: Vec<f32> = kind.iter().zip(height).filter(|(kind, _)| **kind == GroundKind::Snow).map(|(_, h)| *h).collect();
    if snowy.is_empty() {
        return None;
    }
    snowy.sort_by(f32::total_cmp);
    let mut all = height.to_vec();
    all.sort_by(f32::total_cmp);
    Some(snowy[snowy.len() / 2].max(all[all.len() * 999 / 1000] * HIGH))
}

/// 0 to 1 of snow on ground of this height. `shaded` runs from -1 on a slope
/// that faces the sun to 1 on one that faces away.
pub fn snow_at(height: f32, line: f32, shaded: f32, at: Vec2, salt: u32) -> f32 {
    let broken = (noise(at * 0.21, salt) - 0.5) * 2.6 + (noise(at * 0.8, salt ^ 1) - 0.5) * 0.9;
    ramp(-1.2, 2.6, height - line + shaded * 2.6 + broken)
}

/// The ground under a snow field.
pub fn without_snow(kind: GroundKind, steep: f32) -> GroundKind {
    match kind {
        GroundKind::Snow if steep > 0.45 => GroundKind::Rock,
        GroundKind::Snow if steep > 0.18 => GroundKind::Scree,
        GroundKind::Snow => GroundKind::Alpine,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(x: usize, z: usize) -> usize {
        z * TILES + x
    }

    /// Meadow west and steppe east, speckled with everything else.
    fn motley() -> Vec<GroundKind> {
        (0..TILES * TILES)
            .map(|i| {
                let (x, z) = (i % TILES, i / TILES);
                if x == 10 {
                    return GroundKind::Riverbed;
                }
                match (x / 5 + z / 5 * 7) % 9 {
                    0 => GroundKind::Wheat,
                    1 => GroundKind::Chalk,
                    2 => GroundKind::Maquis,
                    _ if x < TILES / 2 => GroundKind::Meadow,
                    _ => GroundKind::Steppe,
                }
            })
            .collect()
    }

    #[test]
    fn speckles_give_way_to_the_country_around_them() {
        let kind = motley();
        let composed = compose(&kind, &kind, &[], 7);
        // Both sides of the river stay as they are and tell nothing.
        let borders = |kind: &[GroundKind]| (0..kind.len() - 1).filter(|i| i % TILES > 10 && kind[*i] != kind[i + 1]).count();
        assert!(borders(&composed) * 12 < borders(&kind), "{} of {}", borders(&composed), borders(&kind));
        assert_eq!(composed[index(120, 200)], GroundKind::Meadow);
        assert_eq!(composed[index(380, 200)], GroundKind::Steppe);
        assert!((0..TILES).all(|z| composed[index(10, z)] == GroundKind::Riverbed), "water stays where it was");
    }

    #[test]
    fn fields_stand_only_by_homes_and_rivers() {
        let mut kind = vec![GroundKind::Wheat; TILES * TILES];
        for z in 0..TILES {
            kind[index(10, z)] = GroundKind::Riverbed;
            for x in 200..TILES {
                kind[index(x, z)] = GroundKind::Pasture;
            }
        }
        let seat = Vec2::splat(120.0) - APRON as f32;
        let composed = compose(&kind, &kind, &[seat], 7);
        assert_eq!(composed[index(120, 124)], GroundKind::Wheat);
        assert_eq!(composed[index(13, 300)], GroundKind::Wheat);
        assert_eq!(composed[index(120, 300)], GroundKind::Pasture);
    }

    #[test]
    fn a_world_of_fields_far_from_home_still_becomes_country() {
        let kind = vec![GroundKind::Fallow; TILES * TILES];
        assert!(compose(&kind, &kind, &[], 7).iter().all(|kind| *kind == GroundKind::Pasture));
    }

    #[test]
    fn snow_lies_high_and_longest_in_the_shade() {
        let height: Vec<f32> = (0..1000).map(|i| i as f32 * 0.01).collect();
        let kind: Vec<_> = (0..1000).map(|i| if i % 3 == 0 { GroundKind::Snow } else { GroundKind::Rock }).collect();
        let line = snow_line(&kind, &height).unwrap();
        assert!(line > 5.0, "snow on low ground does not draw the line down: {line}");
        assert!(snow_line(&[GroundKind::Rock], &[9.0]).is_none());
        let mean = |height: f32, shaded: f32| {
            (0..400).map(|i| snow_at(height, line, shaded, Vec2::splat(i as f32 * 1.7), 3)).sum::<f32>() / 400.0
        };
        assert!(mean(line - 4.0, 1.0) < 0.05 && mean(line + 5.0, 0.0) > 0.95);
        assert!(mean(line + 0.5, 1.0) > mean(line + 0.5, -1.0) + 0.3);
    }
}
