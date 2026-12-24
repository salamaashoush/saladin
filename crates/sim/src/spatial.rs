use crate::math::V2;

/// Everybody by the tile he stands on, rebuilt in one pass and without
/// allocating once warm. Those of one tile keep the order they came in.
#[derive(Default)]
pub struct Buckets {
    size: i32,
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Buckets {
    fn cell(&self, x: i32, y: i32) -> usize {
        (y.clamp(0, self.size - 1) * self.size + x.clamp(0, self.size - 1)) as usize
    }

    fn cell_of(&self, p: V2) -> usize {
        self.cell(p.x.floor().to_num(), p.y.floor().to_num())
    }

    pub fn fill(&mut self, size: i32, places: impl Iterator<Item = V2> + Clone) {
        self.size = size.max(1);
        self.start.clear();
        self.start.resize((self.size * self.size) as usize + 1, 0);
        let mut count = 0;
        for p in places.clone() {
            let c = self.cell_of(p);
            self.start[c] += 1;
            count += 1;
        }
        let mut sum = 0;
        for s in &mut self.start {
            sum += *s;
            *s = sum;
        }
        self.items.clear();
        self.items.resize(count, 0);
        // Filled from the back, so the counts end as the cells' first places.
        for (n, p) in places.enumerate() {
            let c = self.cell_of(p);
            self.start[c] -= 1;
            self.items[self.start[c] as usize] = n as u32;
        }
    }

    /// Everybody on the tiles within `reach` of the one under `p`, in no order
    /// a caller may lean on beyond being the same everywhere.
    pub fn near(&self, p: V2, reach: i32) -> impl Iterator<Item = usize> + '_ {
        let (x, y): (i32, i32) = (p.x.floor().to_num(), p.y.floor().to_num());
        let last = self.size - 1;
        ((y - reach).max(0)..=(y + reach).min(last)).flat_map(move |row| {
            let (a, b) = (self.cell((x - reach).max(0), row), self.cell((x + reach).min(last), row));
            self.items[self.start[a] as usize..self.start[b + 1] as usize].iter().map(|&n| n as usize)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fx;

    #[test]
    fn a_look_round_finds_exactly_the_neighbours() {
        let at = |x: i32, y: i32| V2::new(Fx::from_num(x), Fx::from_num(y));
        let places: Vec<V2> = (0..400).map(|i| at(i * 7 % 23, i * 13 % 23)).collect();
        let mut b = Buckets::default();
        for _ in 0..2 {
            b.fill(23, places.iter().copied());
            for home in [at(0, 0), at(11, 11), at(22, 22), at(0, 22)] {
                let mut found: Vec<usize> = b.near(home, 2).collect();
                found.sort_unstable();
                let close = |p: &V2| (p.x - home.x).abs() <= 2 && (p.y - home.y).abs() <= 2;
                let want: Vec<usize> = (0..places.len()).filter(|&i| close(&places[i])).collect();
                assert_eq!(found, want);
            }
        }
    }
}
