use crate::enums::u8_enum;
use serde::{Deserialize, Serialize};

u8_enum!(Good {
    Wood = 0, Stone = 1, Iron = 2, Gold = 3, Grain = 4, Flour = 5, Food = 6, Arms = 7, Pitch = 8,
} default Wood);

pub const GOODS: usize = Good::ALL.len();

/// An amount of every good: a stock, a price or a load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goods(pub [i32; GOODS]);

impl Goods {
    pub const NONE: Goods = Goods([0; GOODS]);

    pub const fn of(list: &[(Good, i32)]) -> Goods {
        let mut out = [0; GOODS];
        let mut i = 0;
        while i < list.len() {
            out[list[i].0 as usize] += list[i].1;
            i += 1;
        }
        Goods(out)
    }

    pub fn get(&self, good: Good) -> i32 {
        self.0[good as usize]
    }

    pub fn add(&mut self, good: Good, amount: i32) {
        let slot = &mut self.0[good as usize];
        *slot = slot.saturating_add(amount).max(0);
    }

    pub fn add_all(&mut self, other: &Goods) {
        for &good in Good::ALL {
            self.add(good, other.get(good));
        }
    }

    pub fn times(&self, n: i32) -> Goods {
        Goods(self.0.map(|v| v.saturating_mul(n)))
    }

    /// `self * num / den`, floored per good in integers.
    pub fn share(&self, num: i32, den: i32) -> Goods {
        Goods(self.0.map(|v| (i64::from(v) * i64::from(num) / i64::from(den.max(1))) as i32))
    }

    pub fn covers(&self, price: &Goods) -> bool {
        self.lacking(price).is_none()
    }

    /// The first good this stock is short of, and by how much.
    pub fn lacking(&self, price: &Goods) -> Option<(Good, i32)> {
        Good::ALL.iter().find_map(|&g| {
            let short = price.get(g) - self.get(g);
            (short > 0).then_some((g, short))
        })
    }

    /// Take the whole price or nothing.
    pub fn pay(&mut self, price: &Goods) -> bool {
        if !self.covers(price) {
            return false;
        }
        for (have, cost) in self.0.iter_mut().zip(price.0) {
            *have -= cost;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_paid_whole_or_not_at_all() {
        let mut stock = Goods::of(&[(Good::Wood, 50), (Good::Stone, 10)]);
        let price = Goods::of(&[(Good::Wood, 30), (Good::Stone, 20)]);
        assert_eq!(stock.lacking(&price), Some((Good::Stone, 10)));
        assert!(!stock.pay(&price));
        assert_eq!(stock.get(Good::Wood), 50, "a refused price took something");
        stock.add(Good::Stone, 15);
        assert!(stock.pay(&price));
        assert_eq!((stock.get(Good::Wood), stock.get(Good::Stone)), (20, 5));
    }
}
