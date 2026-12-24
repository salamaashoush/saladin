use crate::map::Tile;
use crate::math::{Fx, V2};
use serde::{Deserialize, Serialize};

/// Tiles across one cell of the sight grid, and cells across the largest map.
pub const SIGHT_CELL: i32 = 4;
pub const SIGHT_SIDE: i32 = crate::WORLD_SIZE / SIGHT_CELL;
const WORDS: usize = (SIGHT_SIDE * SIGHT_SIDE) as usize / 64;

/// What one team sees now and has ever seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    now: Vec<u64>,
    known: Vec<u64>,
}

impl Default for Sight {
    fn default() -> Sight {
        Sight { now: vec![0; WORDS], known: vec![0; WORDS] }
    }
}

fn bit(t: Tile) -> Option<(usize, u64)> {
    let (x, y) = (t.tx.div_euclid(SIGHT_CELL), t.ty.div_euclid(SIGHT_CELL));
    let inside = (0..SIGHT_SIDE).contains(&x) && (0..SIGHT_SIDE).contains(&y);
    let i = (y * SIGHT_SIDE + x) as usize;
    inside.then(|| (i / 64, 1 << (i % 64)))
}

impl Sight {
    pub fn close_eyes(&mut self) {
        self.now.fill(0);
    }

    pub fn look(&mut self, from: V2, radius: Fx) {
        let home = Tile::under(from);
        let reach = radius.ceil().to_num::<i32>() / SIGHT_CELL + 1;
        // Half a cell's diagonal, so the cell under every point in reach counts.
        let far = radius + crate::fx!("3");
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let t = Tile::new(
                    (home.tx.div_euclid(SIGHT_CELL) + dx) * SIGHT_CELL + SIGHT_CELL / 2,
                    (home.ty.div_euclid(SIGHT_CELL) + dy) * SIGHT_CELL + SIGHT_CELL / 2,
                );
                let corner = V2::new(Fx::from_num(t.tx), Fx::from_num(t.ty));
                if crate::math::dist2(corner, from) <= far * far
                    && let Some((word, mask)) = bit(t)
                {
                    self.now[word] |= mask;
                    self.known[word] |= mask;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_covers_its_radius_and_leaves_a_memory() {
        let at = |x: i32, y: i32| V2::new(Fx::from_num(x), Fx::from_num(y));
        let mut s = Sight::default();
        s.look(at(100, 100), Fx::from_num(12));
        for (x, y) in [(100, 100), (112, 100), (100, 88), (108, 108)] {
            assert!(s.sees(at(x, y)), "blind at {x},{y}");
        }
        assert!(!s.sees(at(125, 100)));
        s.close_eyes();
        assert!(!s.sees(at(100, 100)) && s.knows(at(100, 100)));
        s.look(at(0, 0), Fx::from_num(12));
        assert!(s.sees(at(1, 1)) && !s.sees(at(-1, 0)));
    }
}
