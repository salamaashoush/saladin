use crate::map::GameMap;
use crate::math::{Fx, V2, step_toward};
use crate::terrain::Domain;

/// One step toward `goal` that can never leave the mover's own domain. A blocked
/// step slides along whichever axis is still open, and otherwise stands. Fixed
/// point drift and shoving make a clear path no guarantee, so the last test is here.
pub fn step_in_domain(
    map: &GameMap,
    domain: Domain,
    open: &impl Fn(V2) -> bool,
    pos: V2,
    goal: V2,
    step: Fx,
) -> V2 {
    let want = step_toward(pos, goal, step, crate::fx!("0.001")).pos;
    let ok = |p: V2| map.segment_clear(domain, pos, p) && open(p);
    [want, V2::new(want.x, pos.y), V2::new(pos.x, want.y)]
        .into_iter()
        .find(|&p| p != pos && ok(p))
        .unwrap_or(pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_never_leaves_its_domain_whatever_the_goal() {
        let map = GameMap::from_ascii("~~~~~\n~~..~\n~~..~\n~~~~~\n~~~~~");
        for (domain, start) in [(Domain::Sea, (0, 0)), (Domain::Land, (2, 1))] {
            for ty in 0..5 {
                for tx in 0..5 {
                    let goal = crate::map::Tile::new(tx, ty).centre();
                    let mut p = crate::map::Tile::new(start.0, start.1).centre();
                    for _ in 0..120 {
                        p = step_in_domain(&map, domain, &|_| true, p, goal, crate::fx!("0.13"));
                        assert!(map.point_clear(domain, p), "{domain:?} stood at {p:?}");
                    }
                }
            }
        }
    }
}
