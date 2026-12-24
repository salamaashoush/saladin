//! What a team sees, what it has spotted there, and what it remembers.

use crate::biomes::Biome;
use crate::map::{GameMap, Tile};
use crate::math::{Fx, V2, dist2};
use crate::structures::{BuildState, BuildingKind};
use crate::terrain::Domain;
use serde::{Deserialize, Serialize};

/// Tiles across one cell of the sight grid, and cells across the largest map.
pub const SIGHT_CELL: i32 = 4;
pub const SIGHT_SIDE: i32 = crate::WORLD_SIZE / SIGHT_CELL;
const CELLS: usize = (SIGHT_SIDE * SIGHT_SIDE) as usize;
const WORDS: usize = CELLS / 64;

/// A halted company under trees, or a trap in the grass, is found from here.
pub const COVER_SPOT: Fx = crate::fx!("5");
/// High ground adds up to a quarter to what a man oversees.
pub const HIGH_SIGHT: Fx = crate::fx!("0.25");
/// Height above the land around it that earns the whole of that quarter.
const HIGH_AT: Fx = crate::fx!("5");
/// Eyes above the ground, and how far each storey of a wall lifts them.
const EYES: Fx = crate::fx!("1.6");
const STOREY: Fx = crate::fx!("1.5");
/// Ground this much above the line of sight hides what lies behind it.
const HIDES: Fx = crate::fx!("0.8");

/// Whether a man standing still here cannot be told from the trees.
pub fn covers(biome: Biome) -> bool {
    matches!(biome, Biome::Forest | Biome::Pine | Biome::OliveGrove)
}

/// The last a team saw of a building that is not its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub id: u64,
    pub owner: u64,
    pub kind: BuildingKind,
    pub at: Tile,
    pub facing: u8,
    pub level: u8,
    pub state: BuildState,
    pub hp: i32,
    pub open: bool,
}

/// What one team sees now and has ever seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    now: Vec<u64>,
    known: Vec<u64>,
    /// Companies and lone people of others it can make out, by id.
    pub spotted: Vec<u64>,
    /// Other teams' buildings as last seen, by id.
    pub memory: Vec<Memory>,
}

impl Default for Sight {
    fn default() -> Sight {
        Sight { now: vec![0; WORDS], known: vec![0; WORDS], spotted: Vec::new(), memory: Vec::new() }
    }
}

fn cell_of(t: Tile) -> Option<usize> {
    let (x, y) = (t.tx.div_euclid(SIGHT_CELL), t.ty.div_euclid(SIGHT_CELL));
    let inside = (0..SIGHT_SIDE).contains(&x) && (0..SIGHT_SIDE).contains(&y);
    inside.then_some((y * SIGHT_SIDE + x) as usize)
}

fn bit(t: Tile) -> Option<(usize, u64)> {
    cell_of(t).map(|i| (i / 64, 1 << (i % 64)))
}

/// The lie of the land for looking across it: worked out once from a map.
pub struct Lie {
    /// Mean height of each cell.
    height: Vec<Fx>,
    /// Share of the high ground bonus each cell earns.
    high: Vec<Fx>,
}

impl Lie {
    pub fn of(map: &GameMap) -> Lie {
        Lie::new(|x, y| {
            let t = Tile::new(x, y);
            if !map.contains(t) {
                return Fx::ZERO;
            }
            let p = t.centre();
            if map.passable(Domain::Sea, t) { map.water(p).unwrap_or(Fx::ZERO) } else { map.ground(p) }
        })
    }

    pub fn new(ground: impl Fn(i32, i32) -> Fx) -> Lie {
        let mut height = Vec::with_capacity(CELLS);
        for y in 0..SIGHT_SIDE {
            for x in 0..SIGHT_SIDE {
                let sum: Fx = [(1, 1), (3, 1), (1, 3), (3, 3)]
                    .into_iter()
                    .map(|(dx, dy)| ground(x * SIGHT_CELL + dx, y * SIGHT_CELL + dy))
                    .sum();
                height.push(sum / 4);
            }
        }
        let mut high = Vec::with_capacity(CELLS);
        for y in 0..SIGHT_SIDE {
            for x in 0..SIGHT_SIDE {
                let (mut sum, mut n) = (Fx::ZERO, 0);
                for dy in -3..=3 {
                    for dx in -3..=3 {
                        let (cx, cy) = (x + dx, y + dy);
                        if (0..SIGHT_SIDE).contains(&cx) && (0..SIGHT_SIDE).contains(&cy) {
                            sum += height[(cy * SIGHT_SIDE + cx) as usize];
                            n += 1;
                        }
                    }
                }
                let above = height[(y * SIGHT_SIDE + x) as usize] - sum / n;
                high.push((above / HIGH_AT).clamp(Fx::ZERO, Fx::ONE));
            }
        }
        Lie { height, high }
    }

    /// How far a man here sees who sees `radius` on the flat.
    pub fn reach(&self, from: V2, radius: Fx) -> Fx {
        let share = cell_of(Tile::under(from)).map_or(Fx::ZERO, |i| self.high[i]);
        radius * (Fx::ONE + HIGH_SIGHT * share)
    }
}

impl Sight {
    pub fn close_eyes(&mut self) {
        self.now.fill(0);
    }

    /// With no fog there is nothing left to find out.
    pub fn see_all(&mut self) {
        self.now.fill(u64::MAX);
        self.known.fill(u64::MAX);
    }

    fn mark(&mut self, i: usize) {
        self.now[i / 64] |= 1 << (i % 64);
        self.known[i / 64] |= 1 << (i % 64);
    }

    /// Open the ground a man at `from`, `storeys` up, looks over. A ridge between
    /// hides what lies behind it.
    pub fn look(&mut self, lie: &Lie, from: V2, radius: Fx, storeys: u8) {
        let home = Tile::under(from);
        let Some(here) = cell_of(home) else { return };
        let radius = lie.reach(from, radius);
        let (hx, hy) = (home.tx.div_euclid(SIGHT_CELL), home.ty.div_euclid(SIGHT_CELL));
        let eye = lie.height[here] + EYES + STOREY * Fx::from_num(storeys);
        let reach = radius.ceil().to_num::<i32>() / SIGHT_CELL + 1;
        // Half a cell's diagonal, so the cell under every point in reach counts.
        let far = radius + crate::fx!("3");
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (x, y) = (hx + dx, hy + dy);
                if !(0..SIGHT_SIDE).contains(&x) || !(0..SIGHT_SIDE).contains(&y) {
                    continue;
                }
                let middle = V2::new(
                    Fx::from_num(x * SIGHT_CELL + SIGHT_CELL / 2),
                    Fx::from_num(y * SIGHT_CELL + SIGHT_CELL / 2),
                );
                if dist2(middle, from) <= far * far && open_line(lie, (hx, hy), (dx, dy), eye) {
                    self.mark((y * SIGHT_SIDE + x) as usize);
                }
            }
        }
    }

    pub fn sees(&self, p: V2) -> bool {
        bit(Tile::under(p)).is_some_and(|(w, m)| self.now[w] & m != 0)
    }

    pub fn knows(&self, p: V2) -> bool {
        bit(Tile::under(p)).is_some_and(|(w, m)| self.known[w] & m != 0)
    }

    pub fn spots(&self, id: u64) -> bool {
        self.spotted.binary_search(&id).is_ok()
    }

    pub fn recall(&self, building: u64) -> Option<&Memory> {
        self.memory.binary_search_by_key(&building, |m| m.id).ok().map(|i| &self.memory[i])
    }
}

/// Whether the line from an eye to a man standing `d` cells away clears the land.
fn open_line(lie: &Lie, home: (i32, i32), d: (i32, i32), eye: Fx) -> bool {
    let steps = d.0.abs().max(d.1.abs());
    if steps < 2 {
        return true;
    }
    let at = |x: i32, y: i32| lie.height[(y * SIGHT_SIDE + x) as usize];
    let there = at(home.0 + d.0, home.1 + d.1) + EYES;
    let part = |n: i32, i: i32| (2 * n * i + n.signum() * steps) / (2 * steps);
    (1..steps).all(|i| {
        let line = eye + (there - eye) * i64::from(i) / i64::from(steps);
        at(home.0 + part(d.0, i), home.1 + part(d.1, i)) <= line + HIDES
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> V2 {
        V2::new(Fx::from_num(x), Fx::from_num(y))
    }

    #[test]
    fn a_look_covers_its_radius_and_leaves_a_memory() {
        let flat = Lie::new(|_, _| Fx::ZERO);
        let mut s = Sight::default();
        s.look(&flat, at(100, 100), Fx::from_num(12), 0);
        for (x, y) in [(100, 100), (112, 100), (100, 88), (108, 108)] {
            assert!(s.sees(at(x, y)), "blind at {x},{y}");
        }
        assert!(!s.sees(at(125, 100)));
        s.close_eyes();
        assert!(!s.sees(at(100, 100)) && s.knows(at(100, 100)));
        s.look(&flat, at(0, 0), Fx::from_num(12), 0);
        assert!(s.sees(at(1, 1)) && !s.sees(at(-1, 0)));
    }

    #[test]
    fn a_ridge_hides_the_valley_behind_it_and_a_man_on_it_sees_further() {
        let ridge = Lie::new(|x, _| if (108..112).contains(&x) { Fx::from_num(6) } else { Fx::ZERO });
        let look = |from: V2, storeys| {
            let mut s = Sight::default();
            s.look(&ridge, from, Fx::from_num(16), storeys);
            s
        };
        let low = look(at(101, 100), 0);
        assert!(low.sees(at(105, 100)) && low.sees(at(110, 100)), "the ridge itself is in plain view");
        assert!(!low.sees(at(114, 100)) && low.sees(at(88, 100)));
        let crest = look(at(110, 100), 0);
        assert!(crest.sees(at(127, 100)) && crest.sees(at(93, 100)));
        assert!(!look(at(101, 100), 0).sees(at(120, 100)));
        assert!(ridge.reach(at(110, 100), Fx::from_num(16)) > Fx::from_num(18));
        assert!(look(at(101, 100), 9).sees(at(114, 100)), "a tall tower looks over a ridge");
    }
}
