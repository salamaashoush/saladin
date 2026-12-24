//! The season a sown field runs through. Soil decides how big the harvest is,
//! hands decide how soon it ripens, and then it has to be carried home before it
//! falls.

use crate::constants::{FARM_CAP_MAX, FARM_CAP_MIN, FARM_LODGE_DIVISOR, FARM_MIN_FERTILITY, FARM_SOIL_RICH};
use crate::constants::{BUILDER_RATE, MAX_BUILDERS};
use crate::math::Fx;

/// Grain one reaper cuts and carries at a time: a thick stand fills his arms
/// where a thin one does not, so rich soil saves walking as well as waiting.
pub fn sheaf(cap: i32) -> i32 {
    2 + cap / 16
}
pub const REAP_SECS: Fx = crate::fx!("5");
/// Share of a full harvest that rain alone brings in one economy tick, and what
/// the first pair of hands adds to it.
const RAIN: Fx = crate::fx!("0.01");
const TENDED: Fx = crate::fx!("0.008");

/// Work per second from `hands` together, with diminishing returns.
pub fn build_rate(hands: i32) -> Fx {
    Fx::from_num(BUILDER_RATE[hands.clamp(0, MAX_BUILDERS) as usize]) / 100
}

/// How much standing crop ground of this fertility carries at harvest.
pub fn field_cap(soil: Fx) -> i32 {
    let t = ((soil - FARM_MIN_FERTILITY) / (FARM_SOIL_RICH - FARM_MIN_FERTILITY)).clamp(Fx::ZERO, Fx::ONE);
    FARM_CAP_MIN + (t * Fx::from_num(FARM_CAP_MAX - FARM_CAP_MIN)).round().to_num::<i32>()
}

/// Crop gained in economy tick `n`. The whole numbers of successive ticks add up
/// to the exact rate, so a slightly better soil is a slightly better farm.
pub fn field_growth(hands: i32, cap: i32, n: u64) -> i32 {
    let rate = Fx::from_num(cap.max(0)) * (RAIN + TENDED * build_rate(hands));
    let n = Fx::from_num(n % 1000);
    ((rate * (n + Fx::ONE)).floor() - (rate * n).floor()).to_num()
}

/// Crop a field nobody has cut loses in economy tick `n` once it lodges, adding
/// up exactly as growth does.
pub fn lodge_loss(cap: i32, n: u64) -> i32 {
    let (cap, n) = (i64::from(cap.max(0)), (n % 1000) as i64);
    let by = |n: i64| cap * n / i64::from(FARM_LODGE_DIVISOR);
    (by(n + 1) - by(n)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds from bare earth to ripe.
    fn season(hands: i32, cap: i32) -> i32 {
        let mut crop = 0;
        let mut n = 0;
        while crop < cap {
            crop += field_growth(hands, cap, n);
            n += 1;
        }
        n as i32 * 2
    }

    #[test]
    fn richer_soil_carries_a_bigger_harvest_in_the_same_season() {
        let caps: Vec<i32> = (0..=40)
            .map(|n| field_cap(FARM_MIN_FERTILITY + (FARM_SOIL_RICH - FARM_MIN_FERTILITY) * n / 40))
            .collect();
        assert_eq!((caps[0], *caps.last().unwrap()), (FARM_CAP_MIN, FARM_CAP_MAX));
        assert!(caps.windows(2).all(|w| w[0] < w[1]), "two soils are the same farm: {caps:?}");
        for h in 0..=3 {
            let (poor, rich) = (season(h, FARM_CAP_MIN), season(h, FARM_CAP_MAX));
            assert!((poor - rich).abs() <= 4, "{h} hands: {poor} s and {rich} s");
        }
    }

    #[test]
    fn every_hand_hastens_the_season_and_each_a_little_less() {
        for cap in FARM_CAP_MIN..=FARM_CAP_MAX {
            let s: Vec<i32> = (0..=3).map(|h| season(h, cap)).collect();
            assert!((190..=210).contains(&s[0]), "rain alone takes {} s", s[0]);
            assert!((60..=80).contains(&s[3]), "three hands take {} s", s[3]);
            assert!(s.windows(2).all(|w| w[1] < w[0]), "{s:?}");
            assert!(s[0] - s[1] > s[1] - s[2], "{s:?}");
        }
    }

    #[test]
    fn a_fallen_crop_can_still_be_saved_in_part() {
        for cap in FARM_CAP_MIN..=FARM_CAP_MAX {
            let mut crop = cap;
            let ticks = (0..).take_while(|&n| {
                crop -= lodge_loss(cap, n);
                crop > 0
            });
            let ticks = ticks.count();
            assert!((30..=50).contains(&ticks), "{cap} is gone in {ticks} ticks");
        }
    }
}
