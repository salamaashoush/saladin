//! Boats and schools. A boat rows out to where the fish are, casts and rows
//! home, so a fishery is worth what lies near it. A school breeds best when it
//! is half its full size, so a crew lets one alone that has grown thin.

use crate::flow::TILE;
use crate::map::{Domain, GameMap, Tile};
use crate::math::{Fx, V2, dist2};
use crate::prospect::around;

/// Boats of one fishery.
pub const BOATS: u8 = 3;
/// How far from its fishery a boat goes, as the gull flies.
pub const REACH: Fx = crate::fx!("16");
/// And by the way it has to row.
const ROW: u32 = 26 * TILE;
/// Water a boat keeps between itself and the next, from middle to middle.
pub const ROOM: Fx = crate::fx!("2.4");
/// Tiles a second under oars.
pub const BOAT_SPEED: Fx = crate::fx!("2");
/// Seconds the net is down.
pub const NET_SECS: Fx = crate::fx!("9");
/// What a net brings up from a school at its fullest, and from the last of one.
pub const FULL_NET: i32 = 12;
const THIN_NET: i32 = 3;
/// Hundredths of its full size under which nobody casts at a school.
const REST: i32 = 40;
/// A boat will not go nearer to an enemy ship.
pub const SHY: Fx = crate::fx!("11");

/// Part of the stock born in one economy tick while there is room for it, and
/// part of the whole that swims in from elsewhere.
const BREED: Fx = crate::fx!("0.045");
const STRAY: Fx = crate::fx!("0.002");
const BEATS_A_MINUTE: i32 = 30;

/// Fish in one net from a school of `left` out of `cap`.
pub fn net(left: i32, cap: i32) -> i32 {
    let left = left.max(0);
    (THIN_NET + (FULL_NET - THIN_NET) * left / cap.max(1)).min(left)
}

/// Nets a school can spare now.
pub fn ready(left: i32, cap: i32) -> i32 {
    let spare = left - cap * REST / 100;
    if spare > 0 { spare / FULL_NET + 1 } else { 0 }
}

fn born(left: i32, cap: i32) -> Fx {
    let (left, cap) = (left.clamp(0, cap), cap.max(1));
    if left == cap {
        return Fx::ZERO;
    }
    let bred = Fx::from_num(left) * BREED * i64::from(cap - left) / i64::from(cap);
    bred + Fx::from_num(cap) * STRAY
}

/// Fish added in economy tick `n`. Successive ticks add up to the exact rate.
pub fn breed(left: i32, cap: i32, n: u64) -> i32 {
    let rate = born(left, cap);
    let n = Fx::from_num(n % 1000);
    let grown: i32 = ((rate * (n + Fx::ONE)).floor() - (rate * n).floor()).to_num();
    grown.min(cap - left).max(0)
}

/// Seconds between two nets of a boat that rows this far, in `TILE`s to a tile.
pub fn trip_secs(way: u32) -> Fx {
    NET_SECS + Fx::from_num(way * 2) / i64::from(TILE) / BOAT_SPEED
}

/// Food a minute that so many boats bring in from one school year in, year out.
pub fn lasting(cap: i32, boats: i32, way: u32) -> i32 {
    let taken = |left: i32| Fx::from_num(net(left, cap) * boats * 60) / trip_secs(way);
    let rest = cap * REST / 100;
    let bred = |left: i32| born(left, cap) * i64::from(BEATS_A_MINUTE);
    let left = (0..=20).rev().map(|n| rest + (cap - rest) * n / 20).find(|&left| taken(left) <= bred(left));
    left.map_or(bred(rest), taken).to_num()
}

/// Food a minute from a full crew sharing these schools as they please, each
/// given as its size and the way there.
pub fn worth(schools: &[(i32, u32)]) -> i32 {
    let mut boats = vec![0; schools.len()];
    let mut total = 0;
    for _ in 0..BOATS {
        let more = |n: usize| {
            let (cap, way) = schools[n];
            lasting(cap, boats[n] + 1, way) - if boats[n] > 0 { lasting(cap, boats[n], way) } else { 0 }
        };
        let Some(best) = (0..schools.len()).max_by_key(|&n| (more(n), std::cmp::Reverse(n))) else { break };
        total += more(best);
        boats[best] += 1;
    }
    total
}

/// Where the boats of a piece lie: the sailable tile beside it with the most
/// open water round it.
pub fn berth(map: &GameMap, sides: impl IntoIterator<Item = Tile>) -> Option<Tile> {
    let open = |t: Tile| (-2..=2).flat_map(|y| (-2..=2).map(move |x| t.step(x, y))).filter(|&t| floats(map, t)).count();
    sides.into_iter().filter(|&t| floats(map, t)).max_by_key(|&t| (open(t), std::cmp::Reverse(t)))
}

pub fn floats(map: &GameMap, t: Tile) -> bool {
    map.point_clear(Domain::Sea, t.centre())
}

/// The way over the water to one tile, from everywhere a boat would come from.
#[derive(Clone, Debug, Default)]
pub struct Chart {
    /// By tile.
    way: Vec<(Tile, u32)>,
}

impl Chart {
    pub fn to(map: &GameMap, goal: Tile) -> Chart {
        let mut way = around(&[goal], ROW, |t| floats(map, t).then_some(TILE));
        way.sort_unstable();
        Chart { way }
    }

    pub fn from(&self, t: Tile) -> Option<u32> {
        self.way.binary_search_by_key(&t, |w| w.0).ok().map(|n| self.way[n].1)
    }

    /// Where a boat at `pos` is `reach` tiles further on, or nothing if there is
    /// no way from there.
    pub fn row(&self, map: &GameMap, pos: V2, reach: Fx) -> Option<V2> {
        const AHEAD: usize = 8;
        let mut at = Tile::under(pos);
        let here = self.from(at)?;
        let mut aim = at.centre();
        let mut best = here;
        // As far along the way as he can see over open water.
        for _ in 0..AHEAD {
            let next = (-1..=1)
                .flat_map(|y| (-1..=1).map(move |x| (x, y)))
                .filter(|&(x, y)| x == 0 || y == 0 || self.from(at.step(x, 0)).is_some() && self.from(at.step(0, y)).is_some())
                .filter_map(|(x, y)| self.from(at.step(x, y)).map(|d| (d, at.step(x, y))))
                .min()?;
            if next.0 >= best {
                break;
            }
            let clear = map.segment_clear(Domain::Sea, pos, next.1.centre());
            if clear || aim == at.centre() && best == here {
                aim = next.1.centre();
            }
            if !clear {
                break;
            }
            (best, at) = next;
        }
        Some(crate::math::step_toward(pos, aim, reach, crate::fx!("0.02")).pos)
    }
}

/// Whether a fishery here could send a boat to a school there.
pub fn in_reach(fishery: V2, school: V2) -> bool {
    dist2(fishery, school) <= REACH * REACH
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stock_after(cap: i32, mut left: i32, take: i32, minutes: u64) -> i32 {
        for n in 0..minutes * BEATS_A_MINUTE as u64 {
            left += breed(left, cap, n);
            // Nets come up evenly through the minute.
            let n = (n % 30) as i32;
            left -= (take * (n + 1) / 30 - take * n / 30).min(left);
        }
        left
    }

    #[test]
    fn a_school_left_alone_fills_up_and_never_overflows() {
        assert_eq!(stock_after(120, 0, 0, 30), 120);
        assert_eq!(stock_after(300, 150, 0, 15), 300);
    }

    #[test]
    fn a_school_bears_some_fishing_and_collapses_under_more() {
        assert!(stock_after(120, 120, 30, 30) > 60);
        assert!(stock_after(120, 120, 60, 30) < 12);
    }

    #[test]
    fn a_crew_stops_while_the_school_can_still_mend() {
        assert_eq!((ready(120, 120), ready(48, 120), ready(0, 120)), (7, 0, 0));
        assert_eq!(ready(49, 120), 1);
        assert!(stock_after(120, 48, 0, 4) > 90, "and it does within minutes");
    }

    #[test]
    fn a_thin_school_gives_thin_nets_and_no_more_than_it_has() {
        assert_eq!(net(120, 120), FULL_NET);
        assert!(net(60, 120) < net(90, 120));
        assert_eq!((net(1, 120), net(0, 120)), (1, 0));
        assert!((0..=300).all(|left| net(left, 300) <= left));
    }

    #[test]
    fn near_schools_are_worth_more_than_far_ones_and_two_more_than_one() {
        let (near, far) = (4 * TILE, 15 * TILE);
        assert!(worth(&[(120, near)]) > worth(&[(120, far)]));
        assert!(worth(&[(120, near), (120, near)]) > worth(&[(120, near)]) * 5 / 4);
        assert_eq!(worth(&[]), 0);
    }

    #[test]
    fn a_boat_rows_round_a_headland_and_home_again() {
        let mut rows = vec!["~".repeat(30); 30];
        for row in rows.iter_mut().take(20) {
            row.replace_range(14..16, "..");
        }
        let map = GameMap::from_ascii(&(rows.join("\n") + "\n"));
        let (home, school) = (Tile::new(10, 10), Tile::new(19, 10));
        for (from, to) in [(home, school), (school, home)] {
            let chart = Chart::to(&map, to);
            let mut at = from.centre();
            let mut steps = 0;
            while at != to.centre() {
                at = chart.row(&map, at, crate::fx!("0.4")).unwrap();
                assert!(map.passable(Domain::Sea, Tile::under(at)), "aground at {at:?}");
                steps += 1;
                assert!(steps < 120, "lost at {at:?}");
            }
            assert!(steps > 40, "no boat goes over land");
        }
    }
}
