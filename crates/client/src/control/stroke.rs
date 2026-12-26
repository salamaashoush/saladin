//! A pull of the hand turned into straight walls: a pencil against a square
//! ruler. A corner is set where the hand turns, and taken back when the hand
//! goes back over it.

use saladin_sim::Tile;
use saladin_sim::placement::{LINE_CORNERS, bent, line_tiles, slanted};

/// Tiles off the ruler's edge before the hand is taken to have turned.
const TURNED: i32 = 2;
/// Tiles of a first stretch before it counts as one. Shorter, and the hand has
/// only now made up its mind which way to go.
const BEGUN: i32 = TURNED + 1;
/// Steps of the hand that say where it is heading. A turn shows as steps to one
/// side; a slanting pull keeps stepping both ways and turns nothing.
const HEADING: usize = 2 * TURNED as usize;

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    corners: Vec<Tile>,
    /// Whether the stretch in hand runs along x, once it is known.
    along_x: Option<bool>,
    trail: Vec<Tile>,
}

/// How far `to` lies along and beside an axis through `from`.
fn split(from: Tile, to: Tile, along_x: bool) -> (i32, i32) {
    let (x, y) = (to.tx - from.tx, to.ty - from.ty);
    if along_x { (x, y) } else { (y, x) }
}

impl Stroke {
    pub fn begin(at: Tile) -> Self {
        Self { corners: vec![at], along_x: None, trail: vec![at] }
    }

    pub fn start(&self) -> Tile {
        self.corners[0]
    }

    fn last(&self) -> Tile {
        self.corners[self.corners.len() - 1]
    }

    /// Whether the hand has turned at least once.
    pub fn turns(&self) -> bool {
        self.corners.len() > 1
    }

    /// Bends the stretch in hand the other way round.
    pub fn flip(&mut self) {
        self.along_x = self.along_x.map(|x| !x);
    }

    /// The hand has come to `hand`. Every tile between counts, so that a quick
    /// pull draws what a slow one does.
    pub fn follow(&mut self, hand: Tile) {
        let was = self.trail[self.trail.len() - 1];
        for t in line_tiles(&[was, hand], 1).into_iter().skip(1) {
            self.step(t);
        }
    }

    fn step(&mut self, t: Tile) {
        self.trail.push(t);
        let old = self.trail.len().saturating_sub(HEADING + 1);
        self.trail.drain(..old);
        let last = self.last();
        let (x, y) = (t.tx - last.tx, t.ty - last.ty);
        if self.turns() && x.abs().max(y.abs()) < TURNED {
            self.corners.pop();
            let (along, _) = split(self.last(), last, true);
            self.along_x = Some(along != 0);
            self.trail = vec![t];
            return;
        }
        let Some(along_x) = self.along_x else {
            if x.abs().max(y.abs()) >= TURNED {
                self.along_x = Some(x.abs() >= y.abs());
            }
            return;
        };
        let (along, beside) = split(last, t, along_x);
        if beside.abs() < TURNED {
            return;
        }
        let begun = if self.turns() { TURNED } else { BEGUN };
        if along.abs() < begun {
            if beside.abs() > along.abs() {
                self.along_x = Some(!along_x);
            }
            return;
        }
        let (on, off) = split(self.trail[0], t, along_x);
        let turned = off.abs() >= TURNED && off.abs() >= 2 * on.abs();
        // The end of the stretch in hand takes two more.
        if turned && self.corners.len() + 2 < LINE_CORNERS {
            self.corners.push(if along_x { Tile::new(t.tx, last.ty) } else { Tile::new(last.tx, t.ty) });
            self.along_x = Some(!along_x);
            self.trail = vec![t];
        }
    }

    /// The corners as they would be laid with the end at `to`. `met` when that
    /// is a piece the line must reach.
    pub fn corners(&self, to: Tile, met: bool) -> Vec<Tile> {
        let mut out = self.corners.clone();
        let last = self.last();
        let along_x = self.along_x.unwrap_or((to.tx - last.tx).abs() >= (to.ty - last.ty).abs());
        let (along, beside) = split(last, to, along_x);
        let n = out.len();
        if met && self.turns() && along != 0 && beside.abs() <= TURNED && split(out[n - 2], last, !along_x).1 == 0 {
            // The corner before slides over, and the last stretch comes in true.
            out[n - 1] = if along_x { Tile::new(last.tx, to.ty) } else { Tile::new(to.tx, last.ty) };
            out.push(to);
        } else {
            out.extend(bent(last, to, along_x, met).into_iter().skip(1));
        }
        out.dedup();
        out
    }

    /// The same with the last stretch taking the slant.
    pub fn slanting(&self, to: Tile, met: bool) -> Vec<Tile> {
        let mut out = self.corners.clone();
        let last = self.last();
        let long_x = (to.tx - last.tx).abs() >= (to.ty - last.ty).abs();
        out.extend(slanted(last, to, self.along_x.is_none_or(|x| x == long_x), met).into_iter().skip(1));
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(way: &[(i32, i32)]) -> Stroke {
        let mut stroke = Stroke::begin(Tile::new(way[0].0, way[0].1));
        way[1..].iter().for_each(|&(x, y)| stroke.follow(Tile::new(x, y)));
        stroke
    }

    fn laid(way: &[(i32, i32)], met: bool) -> Vec<(i32, i32)> {
        let end = way[way.len() - 1];
        pull(way).corners(Tile::new(end.0, end.1), met).iter().map(|t| (t.tx, t.ty)).collect()
    }

    #[test]
    fn a_wall_bends_where_the_hand_did() {
        assert_eq!(laid(&[(0, 0), (10, 0), (10, 6)], false), [(0, 0), (10, 0), (10, 6)]);
        assert_eq!(laid(&[(0, 0), (0, 6), (10, 6)], false), [(0, 0), (0, 6), (10, 6)]);
    }

    #[test]
    fn one_pull_goes_all_the_way_round() {
        let ring = [(0, 0), (12, 0), (12, 9), (0, 9), (0, 0)];
        assert_eq!(laid(&ring, true), ring);
        // A hand is never that steady.
        let shaky = [(0, 0), (6, 1), (12, 0), (13, 4), (12, 9), (5, 8), (1, 9), (1, 1), (0, 0)];
        let round = laid(&shaky, true);
        assert_eq!((round.len(), round[0], round[4]), (5, (0, 0), (0, 0)), "{round:?}");
        assert!(round.windows(2).all(|w| w[0].0 == w[1].0 || w[0].1 == w[1].1), "{round:?}");
    }

    #[test]
    fn going_back_rubs_it_out() {
        assert_eq!(laid(&[(0, 0), (10, 0), (10, 6), (10, 0), (5, 0)], false), [(0, 0), (5, 0)]);
        assert_eq!(laid(&[(0, 0), (10, 0), (10, 6), (10, 0), (10, -6)], false), [(0, 0), (10, 0), (10, -6)]);
    }

    #[test]
    fn a_slanting_pull_bends_once() {
        assert_eq!(laid(&[(0, 0), (14, 14)], false).len(), 3);
        assert_eq!(laid(&[(0, 0), (20, 8)], false), [(0, 0), (20, 0), (20, 8)]);
    }

    #[test]
    fn with_the_slant_asked_for_it_cuts_the_corner() {
        let mut stroke = pull(&[(0, 0), (14, 8)]);
        let laid = |s: &Stroke| s.slanting(Tile::new(14, 8), false).iter().map(|t| (t.tx, t.ty)).collect::<Vec<_>>();
        assert_eq!(laid(&stroke), [(0, 0), (8, 8), (14, 8)]);
        stroke.flip();
        assert_eq!(laid(&stroke), [(0, 0), (6, 0), (14, 8)]);
    }

    #[test]
    fn a_tremble_bends_nothing() {
        assert_eq!(laid(&[(0, 0), (4, 1), (8, 0), (14, 1)], false), [(0, 0), (14, 0)]);
        assert_eq!(laid(&[(0, 0), (2, 0), (2, 9)], false).last(), Some(&(2, 9)));
    }

    #[test]
    fn a_quick_pull_draws_what_a_slow_one_does() {
        let slow: Vec<(i32, i32)> = (0..=10).map(|x| (x, 0)).chain((1..=7).map(|y| (10, y))).collect();
        assert_eq!(laid(&slow, false), laid(&[(0, 0), (10, 0), (10, 7)], false));
    }

    #[test]
    fn corners_stay_within_what_an_order_takes() {
        let steps: Vec<(i32, i32)> = (0..30).map(|n| ((n + 1) / 2 * 6, n / 2 * 6)).collect();
        assert!(laid(&steps, true).len() <= LINE_CORNERS);
    }
}
