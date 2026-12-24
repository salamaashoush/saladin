//! Takes the tile steps and the crumbs out of the generator's stands. Water,
//! shores, cliffs and ploughed land stay exactly where they are.

use bevy::prelude::*;

use super::noise::{noise, ramp};
use super::sim_source::{GroundKind, TILES};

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

/// How far a tile looks for its neighbours' common kind, and the fewest tiles
/// a patch of its class may have.
fn grain(class: Class) -> (isize, usize) {
    match class {
        Class::Fixed | Class::Farmed => (0, 0),
        Class::Wood => (1, 8),
        Class::Bare => (2, 20),
        Class::Open => (3, 48),
    }
}

type Stands = Vec<Option<GroundKind>>;

fn place(i: usize) -> Vec2 {
    Vec2::new((i % TILES) as f32, (i / TILES) as f32)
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

/// Tiles a border strays from where it was laid.
const STRAY: f32 = 2.6;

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
            let q = p + stray * STRAY;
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
                // The trees of a wood hold together, whatever trees they are.
                let same = match wanted {
                    Class::Wood | Class::Bare => stands[j].is_some_and(|k| class(k) == wanted),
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

pub fn compose(kind: &[GroundKind], salt: u32) -> Vec<GroundKind> {
    let mut stands: Stands = kind.iter().copied().map(Some).collect();
    // Outcrops along a cliff are part of it, however small.
    let beside_cliff = |i: usize| beside(i).any(|j| kind[j] == GroundKind::Cliff);
    for (wanted, salt) in [(Class::Wood, salt ^ 0x22), (Class::Bare, salt ^ 0x23), (Class::Open, salt ^ 0x31)] {
        stands = gather(&stands, wanted, salt);
        weed(&mut stands, wanted, |i| wanted == Class::Bare && beside_cliff(i));
    }
    let mut out: Vec<GroundKind> =
        gather(&stands, Class::Open, salt ^ 0x41).into_iter().zip(kind).map(|(stand, was)| stand.unwrap_or(*was)).collect();
    for i in (0..out.len()).filter(|i| kind[*i] == GroundKind::Ford) {
        shingle(&mut out, i);
    }
    out
}

/// Spreads the gravel of a ford up its banks, where hooves keep it bare.
fn shingle(kind: &mut [GroundKind], ford: usize) {
    const REACH: isize = 3;
    let (x, z) = ((ford % TILES) as isize, (ford / TILES) as isize);
    for dz in -REACH..=REACH {
        for dx in -REACH..=REACH {
            let (nx, nz) = (x + dx, z + dz);
            let inside = (0..TILES as isize).contains(&nx) && (0..TILES as isize).contains(&nz);
            if inside && dx * dx + dz * dz <= REACH * REACH {
                let there = &mut kind[nz as usize * TILES + nx as usize];
                if matches!(class(*there), Class::Open | Class::Bare | Class::Wood) || *there == GroundKind::Reeds {
                    *there = GroundKind::Ford;
                }
            }
        }
    }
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

    /// Meadow west and steppe east of a river, a field, a wood and crumbs.
    fn motley() -> Vec<GroundKind> {
        (0..TILES * TILES)
            .map(|i| match (i % TILES, i / TILES) {
                (10, _) => GroundKind::Riverbed,
                (100..109, 200..206) => GroundKind::Wheat,
                (140..170, 200..230) => GroundKind::OakWood,
                (x, z) if x % 7 == 0 && z % 5 == 0 => GroundKind::Chalk,
                (x, _) if x < TILES / 2 => GroundKind::Meadow,
                _ => GroundKind::Steppe,
            })
            .collect()
    }

    #[test]
    fn crumbs_give_way_and_everything_laid_out_stays() {
        let kind = motley();
        let composed = compose(&kind, 7);
        assert!(!composed.contains(&GroundKind::Chalk));
        assert_eq!(composed[index(60, 200)], GroundKind::Meadow);
        assert_eq!(composed[index(380, 200)], GroundKind::Steppe);
        assert_eq!(composed[index(155, 215)], GroundKind::OakWood);
        for fixed in [GroundKind::Riverbed, GroundKind::Wheat] {
            assert!((0..kind.len()).all(|i| (kind[i] == fixed) == (composed[i] == fixed)), "{fixed:?} moved");
        }
    }

    #[test]
    fn gravel_climbs_both_banks_of_a_ford() {
        let mut kind = motley();
        kind[index(10, 100)] = GroundKind::Ford;
        let composed = compose(&kind, 7);
        assert_eq!((composed[index(8, 100)], composed[index(12, 101)]), (GroundKind::Ford, GroundKind::Ford));
        assert_eq!(composed[index(10, 101)], GroundKind::Riverbed);
        assert_ne!(composed[index(15, 100)], GroundKind::Ford);
    }

    #[test]
    fn a_ruled_border_comes_to_wander() {
        let composed = compose(&motley(), 7);
        let border = |z: usize| (11..TILES).filter(|x| composed[index(*x, z)] == GroundKind::Meadow).max().unwrap();
        let (low, high) = (250..400).map(border).fold((usize::MAX, 0), |(a, b), x| (a.min(x), b.max(x)));
        assert!(high > low && high - low < 12, "it runs between {low} and {high}");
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
