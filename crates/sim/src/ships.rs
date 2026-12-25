//! What ships do to one another. A ram opens a hull, fire burns it, and whoever
//! has more fighting men on deck takes it over the side.

use crate::companies::{CompanyKind, Role, company_def};
use crate::formation::heading_dir;
use crate::math::{Fx, V2};

/// Water between two hulls that boarders still get across.
pub const GRAPPLE: Fx = crate::fx!("0.8");
/// Tiles a ship must row before her ram means anything.
pub const RUN: Fx = crate::fx!("3");
/// Seconds an even fight more than won takes to clear a deck.
const CLEARED: Fx = crate::fx!("9");
/// How much stronger boarders have to be to gain any ground.
const EDGE: Fx = crate::fx!("1.15");
/// Warships this near a harbour shut it.
pub const BLOCKADE: Fx = crate::fx!("18");

/// Ships that fight, as against those that only carry.
pub fn is_warship(kind: CompanyKind) -> bool {
    let d = company_def(kind);
    d.role == Role::Hull && d.attack > 0
}

/// Half the length and half the width of a hull, oars and all.
fn half(kind: CompanyKind) -> (Fx, Fx) {
    match kind {
        CompanyKind::Galley => (crate::fx!("1.9"), crate::fx!("0.75")),
        CompanyKind::RoundShip => (crate::fx!("1.85"), crate::fx!("0.75")),
        CompanyKind::FireGalley => (crate::fx!("1.7"), crate::fx!("0.7")),
        _ => (crate::fx!("1.2"), crate::fx!("0.55")),
    }
}

/// How far a ship reaches from her middle toward a place `way` off.
fn extent((kind, heading): (CompanyKind, u8), way: V2) -> Fx {
    let far = way.len();
    let (long, wide) = half(kind);
    if far < crate::fx!("0.05") {
        return wide;
    }
    let bow = heading_dir(heading);
    let (along, across) = (bow.x * way.x + bow.y * way.y, bow.x * way.y - bow.y * way.x);
    (long * along.abs() + wide * across.abs()) / far
}

/// Tiles between the middles of two ships that touch, lying as they do.
pub fn touching(a: (CompanyKind, u8), b: (CompanyKind, u8), way: V2) -> Fx {
    extent(a, way) + extent(b, way)
}

/// Hit points her ram takes off another hull.
pub fn ram(kind: CompanyKind) -> i32 {
    match kind {
        CompanyKind::Galley => 170,
        CompanyKind::FireGalley => 90,
        _ => 0,
    }
}

/// Fighting men of her own, in strength points.
pub fn crew(kind: CompanyKind) -> Fx {
    match kind {
        CompanyKind::Galley => crate::fx!("0.7"),
        CompanyKind::RoundShip => crate::fx!("1.1"),
        CompanyKind::FireGalley => crate::fx!("0.4"),
        CompanyKind::Barge => crate::fx!("0.1"),
        _ => Fx::ZERO,
    }
}

/// Share of the other ship's deck cleared in a second by `ours` against
/// `theirs`; below zero they are thrown back.
pub fn boarding(ours: Fx, theirs: Fx) -> Fx {
    let odds = ours / theirs.max(crate::fx!("0.05"));
    ((odds - EDGE) / CLEARED).clamp(-Fx::ONE / 9, Fx::ONE / 6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx;

    #[test]
    fn an_even_fight_over_the_side_goes_to_nobody_and_soldiers_aboard_decide_it() {
        let galley = crew(CompanyKind::Galley);
        assert!(boarding(galley, galley) < Fx::ZERO);
        let laden = boarding(galley + Fx::ONE, galley);
        assert!(laden > Fx::ZERO && Fx::ONE / laden < 12, "a company aboard takes too long: {laden}");
        assert!(boarding(crew(CompanyKind::RoundShip), galley) > Fx::ZERO, "a high deck is worth nothing");
        assert!(boarding(fx!("0.4"), crew(CompanyKind::RoundShip)) < Fx::ZERO);
    }

    #[test]
    fn ships_lie_close_side_by_side_and_far_apart_bow_to_bow() {
        let g = |heading| (CompanyKind::Galley, heading);
        let east = V2::new(fx!("3"), Fx::ZERO);
        let (bows, flanks, rammed) = (touching(g(0), g(8), east), touching(g(4), g(12), east), touching(g(0), g(4), east));
        assert!(flanks < rammed && rammed < bows, "{flanks} {rammed} {bows}");
        assert!(flanks > Fx::ONE && bows > fx!("3.5"));
    }

    #[test]
    fn every_warship_has_a_way_to_fight_another() {
        for &k in CompanyKind::ALL.iter().filter(|&&k| is_warship(k)) {
            assert!(ram(k) > 0 || crew(k) > Fx::ONE, "{k:?}");
        }
        assert!(!is_warship(CompanyKind::Barge));
    }
}
