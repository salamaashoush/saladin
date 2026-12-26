use crate::formation::{HEADINGS, heading_dir};
use crate::map::GameMap;
use crate::math::{Fx, V2, dist, fx_sqrt, step_toward};
use crate::pathfinding::Spot;
use crate::map::Domain;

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

/// The way a company has come and has yet to go, with its standard on it. Ranks
/// follow the standard along this line, so a column bends where the way bends.
pub struct Trail<'a> {
    pub points: &'a [Spot],
    /// Point the standard is walking toward.
    pub next: usize,
    pub anchor: Spot,
    /// Where it looks when there is no way to go by.
    pub heading: u8,
}

const BEND: Fx = crate::fx!("1.2");

impl Trail<'_> {
    /// The place `ahead` tiles in front of the standard, or behind it when negative.
    pub fn along(&self, ahead: Fx) -> Spot {
        let mut left = ahead.abs();
        let mut here = self.anchor;
        let mut last = here;
        let mut go = |points: &mut dyn Iterator<Item = &Spot>| {
            for &p in points {
                let gap = dist(here.at, p.at);
                if gap >= left {
                    let at = step_toward(here.at, p.at, left, Fx::ZERO).pos;
                    // Between two layers one stands on the nearer of them.
                    let layer = if left + left > gap { p.layer } else { here.layer };
                    return Some(Spot { at, layer });
                }
                if gap > Fx::ZERO {
                    last = here;
                }
                left -= gap;
                here = p;
            }
            None
        };
        let next = self.next.min(self.points.len());
        let found = if ahead >= Fx::ZERO {
            go(&mut self.points[next..].iter())
        } else {
            go(&mut self.points[..next].iter().rev())
        };
        if let Some(spot) = found {
            return spot;
        }
        if ahead >= Fx::ZERO {
            return here;
        }
        // Behind the first point the line simply goes on.
        let back = if here.at == last.at { heading_dir(self.heading).scale(-Fx::ONE) } else { unit(here.at.sub(last.at)) };
        Spot { at: here.at.add(back.scale(left)), layer: here.layer }
    }

    /// How much way lies behind the standard.
    pub fn gone(&self) -> Fx {
        let mut here = self.anchor.at;
        self.points[..self.next.min(self.points.len())].iter().rev().map(|p| dist(std::mem::replace(&mut here, p.at), p.at)).sum()
    }

    /// Which way the line runs at a place on it, eased round corners.
    pub fn course(&self, ahead: Fx) -> V2 {
        let (a, b) = (self.along(ahead - BEND), self.along(ahead + BEND));
        if a.at == b.at { heading_dir(self.heading) } else { unit(b.at.sub(a.at)) }
    }
}

pub fn unit(v: V2) -> V2 {
    let len = v.len();
    if len <= Fx::ZERO { V2::ZERO } else { V2::new(v.x / len, v.y / len) }
}

/// Turn from one compass point toward another by `steps` at most, the short way.
pub fn turn(from: u8, to: u8, steps: u8) -> u8 {
    let n = HEADINGS as u8;
    let right = (to + n - from % n) % n;
    if right <= n / 2 { (from + right.min(steps)) % n } else { (from + n - (n - right).min(steps)) % n }
}

/// How far two bodies closer than `room` are pressed apart: the push on the
/// first. `tie` parts two men on the very same spot.
pub fn press(a: V2, b: V2, room: Fx, tie: u64) -> V2 {
    let gap = a.sub(b);
    let d2 = gap.len2();
    if d2 >= room * room {
        return V2::ZERO;
    }
    if d2 < crate::fx!("0.0001") {
        return heading_dir((tie % HEADINGS as u64) as u8).scale(room / 2);
    }
    let d = fx_sqrt(d2);
    let share = (room - d) / 2 / d;
    V2::new(gap.x * share, gap.y * share)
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

    fn v(x: i32, y: i32) -> V2 {
        V2::new(Fx::from_num(x), Fx::from_num(y))
    }

    #[test]
    fn ranks_follow_the_way_round_a_corner() {
        let points = [v(0, 0), v(10, 0), v(10, 10)].map(Spot::ground);
        let trail = Trail { points: &points, next: 2, anchor: Spot::ground(v(10, 4)), heading: 4 };
        assert_eq!(trail.along(Fx::from_num(-3)).at, v(10, 1));
        assert_eq!(trail.along(Fx::from_num(-6)).at, v(8, 0));
        assert_eq!(trail.along(Fx::from_num(2)).at, v(10, 6));
        assert_eq!(trail.along(Fx::from_num(90)).at, v(10, 10));
        assert_eq!(trail.along(Fx::from_num(-16)).at, v(-2, 0), "the line ends where the way began");
        assert_eq!(trail.course(Fx::from_num(-8)), v(1, 0));
        let bend = trail.course(Fx::from_num(-4));
        assert!(bend.x > Fx::ZERO && bend.y > Fx::ZERO, "the corner is not eased: {bend:?}");
    }

    #[test]
    fn a_man_turns_the_short_way() {
        assert_eq!((turn(1, 15, 1), turn(15, 1, 1), turn(3, 5, 9), turn(0, 8, 3)), (0, 0, 5, 3));
    }

    #[test]
    fn two_men_on_one_spot_come_apart() {
        let room = crate::fx!("0.5");
        let (a, b) = (press(v(3, 3), v(3, 3), room, 7), press(v(3, 3), v(3, 3), room, 12));
        assert!(a != b && a != V2::ZERO);
        assert_eq!(press(v(3, 3), v(4, 3), room, 7), V2::ZERO);
    }
}
