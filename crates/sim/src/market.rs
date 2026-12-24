//! What a merchant pays. Every sale presses a price down and every purchase
//! lifts it, and both drift back, so the market is a way out of a glut and never
//! a second income.

use crate::goods::{GOODS, Good};
use serde::{Deserialize, Serialize};

/// Hundredths of a good's plain worth when nobody has traded.
pub const PAR: i32 = 100;
const FLOOR: i32 = 25;
const CEILING: i32 = 400;
/// The merchant's part, in hundredths, each way.
const SPREAD: i32 = 20;
/// Units that move a price by one hundredth.
const DEPTH: i32 = 5;

/// Gold for a hundred of each good at par.
pub fn worth(good: Good) -> i32 {
    match good {
        Good::Wood => 40,
        Good::Stone => 60,
        Good::Iron => 100,
        Good::Gold => 100,
        Good::Grain | Good::Flour => 30,
        Good::Food => 40,
        Good::Arms => 250,
        Good::Pitch => 120,
    }
}

/// Present price of each good, in hundredths of its worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices(pub [i32; GOODS]);

impl Default for Prices {
    fn default() -> Prices {
        Prices([PAR; GOODS])
    }
}

impl Prices {
    fn at(&self, good: Good) -> i32 {
        self.0[good as usize]
    }

    /// Gold for `amount` sold now, and the prices afterwards.
    pub fn sell(&self, good: Good, amount: i32) -> (i32, Prices) {
        self.deal(good, amount, -1, PAR - SPREAD)
    }

    /// Gold asked for `amount` bought now, and the prices afterwards.
    pub fn buy(&self, good: Good, amount: i32) -> (i32, Prices) {
        self.deal(good, amount, 1, PAR + SPREAD)
    }

    /// Priced unit by unit, so one large deal and many small ones cost the same.
    fn deal(&self, good: Good, amount: i32, way: i32, share: i32) -> (i32, Prices) {
        let mut after = *self;
        let mut sum = 0i64;
        let mut left = amount.max(0);
        while left > 0 {
            let lot = left.min(DEPTH);
            sum += i64::from(lot) * i64::from(after.at(good));
            if lot == DEPTH {
                after.0[good as usize] = (after.at(good) + way).clamp(FLOOR, CEILING);
            }
            left -= lot;
        }
        let gold = sum * i64::from(worth(good)) * i64::from(share);
        let den = 100 * 100 * 100;
        // The fraction always falls to the merchant.
        ((if way < 0 { gold / den } else { (gold + den - 1) / den }) as i32, after)
    }

    /// The most of `good` that `gold` buys now, no more than `most`.
    pub fn affordable(&self, good: Good, gold: i32, most: i32) -> i32 {
        let (mut low, mut high) = (0, most.max(0));
        while low < high {
            let mid = (low + high + 1) / 2;
            if self.buy(good, mid).0 <= gold { low = mid } else { high = mid - 1 }
        }
        low
    }

    /// One step back toward par.
    pub fn settle(&mut self) {
        for p in &mut self.0 {
            *p += (PAR - *p).signum();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_round_trip_earns_anything() {
        for start in [Prices::default(), Prices([40; GOODS]), Prices([300; GOODS])] {
            for &good in Good::ALL {
                for amount in [1, 5, 20, 100, 600] {
                    let (cost, after) = start.buy(good, amount);
                    assert!(after.sell(good, amount).0 < cost, "{good:?} x{amount}");
                    let (got, after) = start.sell(good, amount);
                    assert!(got == 0 || after.affordable(good, got, 5000) < amount, "{good:?} x{amount} back");
                }
            }
        }
    }

    #[test]
    fn a_flooded_market_pays_less_and_recovers() {
        let (first, mut after) = Prices::default().sell(Good::Wood, 100);
        let second = after.sell(Good::Wood, 100).0;
        assert!(second < first, "{second} after {first}");
        for _ in 0..PAR {
            after.settle();
        }
        assert_eq!(after, Prices::default());
    }

    #[test]
    fn many_small_deals_are_no_better_than_one() {
        let whole = Prices::default().sell(Good::Stone, 100).0;
        let (mut p, mut sum) = (Prices::default(), 0);
        for _ in 0..20 {
            let (g, after) = p.sell(Good::Stone, 5);
            (sum, p) = (sum + g, after);
        }
        assert!(sum <= whole);
    }
}
