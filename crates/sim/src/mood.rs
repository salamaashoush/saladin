use crate::enums::u8_enum;
use crate::math::Fx;

u8_enum!(Ration { None = 0, Half = 1, Full = 2, Double = 3 } default Full);
u8_enum!(Tax { None = 0, Light = 1, Fair = 2, Heavy = 3 } default Light);

pub const MOOD_START: i32 = 50;
/// Newcomers walk in at this mood or better, and people leave below the other.
pub const WELCOMING: i32 = 50;
pub const LEAVING: i32 = 25;
/// Seconds between two departures.
pub const DEPARTURE_SECS: u64 = 12;
/// Walking cost, in tiles, within which a house is served.
pub const SERVICE_REACH: i32 = 12;
/// A road tile counts for this much of a tile when service is measured, so a
/// street carries it 20 tiles.
pub const SERVICE_ROAD: Fx = crate::fx!("0.6");

/// Mood the town settles at under a policy, before events. `served` is the share
/// of houses reached by bakery, shrine and market.
pub fn mood_target(ration: Ration, tax: Tax, served: [Fx; 3]) -> i32 {
    let bread = [-30, -10, 0, 15][ration as usize];
    let coin = [10, 0, -10, -25][tax as usize];
    let care: i32 = served
        .iter()
        .map(|s| (*s * 10).round().to_num::<i32>().clamp(0, 10))
        .sum();
    (MOOD_START + bread + coin + care).clamp(0, 100)
}

/// Food `heads` eat in a minute.
pub fn eaten(ration: Ration, heads: i32) -> i32 {
    heads * [0, 1, 2, 4][ration as usize]
}

/// Gold in ten minutes from `heads`.
pub fn taxed(tax: Tax, heads: i32) -> i32 {
    heads * [0, 3, 6, 10][tax as usize]
}

/// The part of `total` that falls due in step `n` of `steps`, so that a small
/// flow is paid in whole numbers and never rounds away.
pub fn due(total: i32, n: u64, steps: u64) -> i32 {
    let (total, n) = (i64::from(total), (n % steps) as i64);
    let steps = steps as i64;
    ((n + 1) * total / steps - n * total / steps) as i32
}

/// Seconds between two arrivals: word of a happy town gets about.
pub fn arrival_secs(mood: i32) -> u64 {
    match mood {
        80.. => 8,
        65.. => 10,
        _ => 12,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_keeps_a_new_town_growing() {
        assert!(mood_target(Ration::default(), Tax::default(), [Fx::ZERO; 3]) >= WELCOMING);
        assert!(mood_target(Ration::Half, Tax::Heavy, [Fx::ZERO; 3]) < LEAVING);
        assert!(mood_target(Ration::Half, Tax::Heavy, [Fx::ONE; 3]) > LEAVING);
    }

    #[test]
    fn small_flows_add_up_to_exactly_what_is_owed() {
        for total in [0, 1, 7, 29, 30, 31, 400] {
            assert_eq!((0..30).map(|n| due(total, n + 60, 30)).sum::<i32>(), total);
        }
    }
}
