//! Tracks between the places people go, bent to the ground.

use super::climate::Climate;
use super::cover::{Cover, Family};
use super::crew::Crew;
use super::grid::*;
use super::noise::Noise;
use super::passes::Terrain;
use super::places::Built;
use crate::fx;
use crate::math::Fx;

pub struct TrackCells {
    pub cells: Vec<usize>,
    pub made: bool,
}

pub struct Roads {
    /// Made roads, quick to walk.
    pub on: Vec<bool>,
    /// Footpaths to single places, no quicker than the ground they cross.
    pub lanes: Vec<bool>,
    pub tracks: Vec<TrackCells>,
    toil: Vec<u32>,
}

impl Roads {
    pub fn new(crew: Crew, seed: u32, t: &Terrain, c: &Climate, cover: &[Cover], built: &[Built]) -> Roads {
        let whim = Noise::new(fx!("0.07"), seed.wrapping_add(97), 3);
        let toil = crew.grid(SIDE, |x, y| {
            let i = y * SIDE + x;
            if !t.walkable[i] || !in_play(i, 1) || built[i] == Built::House {
                return SHUT;
            }
            let mud = if cover[i].family() == Family::Marsh { fx!("4") } else { Fx::ZERO };
            let ford = if t.ford[i] { fx!("3") } else if c.stream(i) { fx!("1") } else { Fx::ZERO };
            toll(fx!("2.3") + whim.at(spot(x, y)) * fx!("1.3") + c.slope[i] * 13 + mud + ford)
        });
        Roads { on: vec![false; CELLS], lanes: vec![false; CELLS], tracks: Vec::new(), toil }
    }

    fn lay(&mut self, path: &[usize], made: bool) {
        let mut piece: Vec<usize> = Vec::new();
        for &i in path {
            let old = self.on[i] || self.lanes[i];
            piece.push(i);
            if old {
                if piece.len() > 2 {
                    self.tracks.push(TrackCells { cells: std::mem::take(&mut piece), made });
                }
                piece = vec![i];
            }
            if made {
                self.on[i] = true;
            } else if !self.on[i] {
                self.lanes[i] = true;
            }
        }
        if piece.len() > 2 {
            self.tracks.push(TrackCells { cells: piece, made });
        }
    }

    /// Join the stops into one network, then add the most useful short cuts.
    pub fn link(&mut self, stops: &[usize]) {
        let from = walk(SIDE, &self.toil, stops, None);
        let mut owner = vec![usize::MAX; CELLS];
        for (k, &s) in stops.iter().enumerate() {
            owner[s] = k;
        }
        let find = |owner: &mut [usize], start: usize| -> usize {
            let mut trail = Vec::new();
            let mut at = start;
            while owner[at] == usize::MAX {
                trail.push(at);
                at = from.from[at] as usize;
            }
            let who = owner[at];
            trail.into_iter().for_each(|i| owner[i] = who);
            who
        };
        // Where the catchments of two stops touch, their cheapest link crosses.
        let mut links: std::collections::BTreeMap<(usize, usize), (u32, usize, usize)> = Default::default();
        for i in 0..CELLS {
            if from.cost[i] == SHUT {
                continue;
            }
            for j in [i + 1, i + SIDE] {
                if j >= CELLS || from.cost[j] == SHUT || (j == i + 1 && j.is_multiple_of(SIDE)) {
                    continue;
                }
                let (a, b) = (find(&mut owner, i), find(&mut owner, j));
                if a != b {
                    let cost = from.cost[i] + from.cost[j];
                    let link = links.entry((a.min(b), a.max(b))).or_insert((SHUT, i, j));
                    *link = (*link).min((cost, i, j));
                }
            }
        }
        let mut ordered: Vec<_> = links.into_iter().map(|((a, b), (cost, i, j))| (cost, a, b, i, j)).collect();
        ordered.sort_unstable();
        let mut parent: Vec<usize> = (0..stops.len()).collect();
        fn top(parent: &[usize], mut a: usize) -> usize {
            while parent[a] != a {
                a = parent[a];
            }
            a
        }
        let (mut tree, mut spare) = (Vec::new(), Vec::new());
        for link in ordered {
            let (a, b) = (top(&parent, link.1), top(&parent, link.2));
            if a != b {
                parent[a] = b;
                tree.push(link);
            } else {
                spare.push(link);
            }
        }
        spare.truncate(stops.len() / 3);
        for (_, _, _, i, j) in tree.into_iter().chain(spare) {
            let mut path = from.path(i);
            path.reverse();
            path.extend(from.path(j));
            self.lay(&path, true);
        }
    }

    /// Run a track from each stop to the nearest road or home.
    pub fn reach(&mut self, stops: &[usize], homes: &[usize], full: &std::collections::BTreeSet<usize>, built: &[Built]) {
        for &i in full {
            self.toil[i] = SHUT;
        }
        for (toil, built) in self.toil.iter_mut().zip(built) {
            match built {
                Built::Open => {}
                // Only the way to its own middle may use a street.
                Built::Street => *toil = 40 * TILE,
                Built::House => *toil = SHUT,
            }
        }
        let roads: Vec<usize> = (0..CELLS).filter(|&i| (self.on[i] || homes.contains(&i)) && self.toil[i] != SHUT).collect();
        if roads.is_empty() {
            return;
        }
        let from = walk(SIDE, &self.toil, &roads, None);
        for &s in stops {
            if from.cost[s] != SHUT && from.cost[s] > 0 {
                self.lay(&from.path(s), false);
            }
        }
    }

    /// Every road to a site ends before its gate.
    pub fn stop_at_gates(&mut self, built: &[Built]) {
        let inside = |i: usize| built[i] != Built::Open;
        for i in (0..CELLS).filter(|&i| inside(i)) {
            (self.on[i], self.lanes[i]) = (false, false);
        }
        self.tracks = std::mem::take(&mut self.tracks)
            .into_iter()
            .flat_map(|t| {
                let pieces: Vec<Vec<usize>> = t.cells.split(|&i| inside(i)).filter(|p| p.len() > 1).map(<[usize]>::to_vec).collect();
                pieces.into_iter().map(move |cells| TrackCells { cells, made: t.made })
            })
            .collect();
    }
}
