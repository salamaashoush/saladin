//! Sweet water for every home. A river may pass one Keep and miss the next, and
//! whoever has none within reach gets a spring-fed pool of his own.

use super::grid::*;
use super::cover::Cover;
use super::layout::Layout;
use super::noise::{Noise, smoothstep};
use super::passes::{Flaw, Terrain};
use crate::fx;
use crate::biomes::biome_def;
use crate::math::Fx;
use crate::placement::BANK_SLOPE;

/// How far off water may lie and still serve a home, and how much of it there must be.
const NEAR: i32 = 19;
const ENOUGH: usize = 14;
const RADIUS: Fx = fx!("3.3");
/// Cells over which the ground comes down to the water.
const BANK: Fx = fx!("4.5");

pub fn dig(l: &mut Layout, z: &mut [Fx]) -> Result<(), Flaw> {
    let edge = Noise::new(fx!("0.16"), l.seed.wrapping_add(131), 3);
    for seat in l.seating.seats.clone() {
        let sweet = |i: usize| l.river[i] || (l.lake[i] && !l.salt[i]);
        if disc(seat, NEAR).filter(|&(i, _)| sweet(i)).count() >= ENOUGH {
            continue;
        }
        let free = |i: usize| {
            in_play(i, 8)
                && l.ramparts.iter().all(|r| !r.runs(i) || r.off(i) > 10)
                && l.gates.iter().all(|g| gap2(g.cell, i) > 14 * 14)
                && gap2(l.seating.city, i) > 24 * 24
                && l.seating.seats.iter().all(|&s| gap2(s, i) >= 15 * 15)
                && disc(i, 8).all(|(j, _)| !l.water(j))
        };
        let fall = |i: usize| {
            let (lo, hi) = disc(i, 5).map(|(j, _)| z[j]).fold((Fx::MAX, Fx::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
            hi - lo
        };
        let at = disc(seat, NEAR).map(|(i, _)| i).filter(|&i| free(i)).min_by_key(|&i| (fall(i), i)).ok_or(Flaw::Parched)?;
        let mut low: Vec<Fx> = disc(at, 5).map(|(j, _)| z[j]).collect();
        low.sort_unstable();
        let level = (low[low.len() / 8] - fx!("0.06")).max(fx!("0.12"));
        for (j, d2) in disc(at, 11) {
            // Measured on a ring, so that the outline is one line however ragged.
            let out = place(j).sub(place(at));
            let ring = if d2 == 0 { place(at) } else { place(at).add(out.scale(fx!("3.5") / root(d2))) };
            let off = root(d2) + edge.at(ring) * fx!("2.6");
            if d2 <= 2 || off < RADIUS {
                l.lake[j] = true;
                l.lake_level[j] = level;
            } else {
                z[j] = level + fx!("0.06") + (z[j] - level - fx!("0.06")) * smoothstep(RADIUS, RADIUS + BANK, off);
            }
        }
    }
    Ok(())
}

/// People keep the reeds down where they come to the water from home.
pub fn clear_landing(l: &Layout, seat: usize, cover: &mut [Cover]) {
    let reedy = |c: Cover| matches!(c, Cover::Reeds | Cover::Marsh);
    for (i, d2) in disc(seat, NEAR + 5).filter(|&(i, _)| reedy(cover[i])).collect::<Vec<_>>() {
        let (mut behind, mut all) = (0, 0);
        for (j, _) in disc(i, 3).filter(|&(j, _)| l.river[j] || l.lake[j]) {
            behind += usize::from(gap2(j, seat) > d2);
            all += 1;
        }
        if behind * 2 > all {
            cover[i] = Cover::Pasture;
        }
    }
}

/// Whether a wheel can stand by the water of a home, and not in one spot alone.
pub fn within_reach(l: &Layout, t: &Terrain, slope: &[Fx], cover: &[Cover], seat: usize) -> bool {
    let sweet = |i: usize| l.lake[i] && !l.salt[i] || l.river[i] && !t.ford[i];
    let firm = |i: usize| t.walkable[i] && slope[i] <= BANK_SLOPE && biome_def(cover[i].biome()).buildable;
    let stands = |i: usize| {
        let foot = [i, i + 1, i + SIDE, i + SIDE + 1];
        foot.iter().all(|&j| firm(j)) && foot.iter().any(|&j| beside(SIDE, j).any(sweet))
    };
    disc(seat, NEAR + 3).filter(|&(i, _)| in_play(i, 2) && stands(i)).count() >= 5
}
