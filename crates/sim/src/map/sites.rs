//! Where the contested places stand, chosen from finished ground and seats.

use super::*;
use crate::math::dist;

const LATTICE: usize = 6;
const SPACING: Fx = crate::fx!("22");

pub(super) fn place(map: &GameMap) -> Vec<SiteSeed> {
    let seats: Vec<V2> = map.seats.iter().map(|s| s.keep.centre()).collect();
    let taken: std::collections::BTreeSet<Tile> =
        map.nodes.iter().map(|n| Tile::under(n.pos)).collect();
    // A site covers 3x3 and must be reachable on foot from some seat.
    let spots: Vec<Tile> = (8..map.size - 8)
        .step_by(LATTICE)
        .flat_map(|ty| (8..map.size - 8).step_by(LATTICE).map(move |tx| Tile::new(tx, ty)))
        .filter(|t| {
            (-1..=1).all(|dy| {
                (-1..=1).all(|dx| {
                    let t = t.step(dx, dy);
                    map.buildable(t) && !taken.contains(&t)
                })
            }) && map.seats.iter().any(|s| map.region(Domain::Land, t.centre()) == Some(s.region))
        })
        .collect();

    let mut out: Vec<SiteSeed> = Vec::new();
    let mut choose = |kind: SiteKind, from_seats: Fx, score: &dyn Fn(Tile) -> Option<Fx>| {
        // Small islands cannot keep the full distances, so they give way in steps.
        let best = [crate::fx!("1"), crate::fx!("0.7"), crate::fx!("0.45"), crate::fx!("0.25")].iter().find_map(|&ease| {
            let (from_seats, spacing) = (from_seats * ease, SPACING * ease);
            spots
                .iter()
                .filter(|t| seats.iter().all(|s| dist2(*s, t.centre()) >= from_seats * from_seats))
                .filter(|t| out.iter().all(|s| dist2(s.at.centre(), t.centre()) >= spacing * spacing))
                .filter_map(|&t| score(t).map(|v| (v, t)))
                .min()
        });
        if let Some((_, at)) = best {
            out.push(SiteSeed { kind, at });
        }
    };

    let spread = |t: Tile| {
        let d = seats.iter().map(|s| dist(*s, t.centre()));
        let (lo, hi) = d.fold((Fx::MAX, Fx::ZERO), |(lo, hi), d| (lo.min(d), hi.max(d)));
        hi - lo
    };
    choose(SiteKind::City, crate::fx!("40"), &|t| Some(spread(t)));
    for ring in [crate::fx!("50"), crate::fx!("64")] {
        for seat in &seats {
            choose(SiteKind::Village, crate::fx!("36"), &|t| {
                let off = (dist(*seat, t.centre()) - ring).abs();
                (off <= crate::fx!("14")).then(|| off / Fx::from_num(8) - map.tile(t).soil * Fx::from_num(3))
            });
        }
    }
    let centre = seats.iter().fold(V2::ZERO, |a, s| a.add(*s)).scale(Fx::ONE / Fx::from_num(seats.len().max(1) as i32));
    for share in [crate::fx!("0.4"), crate::fx!("0.65")] {
        for seat in &seats {
            let mark = seat.add(centre.sub(*seat).scale(share));
            choose(SiteKind::Well, crate::fx!("30"), &|t| {
                Some(dist(mark, t.centre()) / Fx::from_num(10) + map.tile(t).rain * Fx::from_num(3))
            });
        }
    }
    for (i, seat) in seats.iter().enumerate() {
        let other = seats[(i + 1) % seats.len()];
        let mark = seat.add(other).scale(crate::fx!("0.5"));
        choose(SiteKind::Khan, crate::fx!("36"), &|t| Some(dist(mark, t.centre())));
    }
    out
}
