use crate::enums::u8_enum;
use crate::goods::{Good, Goods};
use crate::math::Fx;
use crate::structures::BuildingKind;

u8_enum!(Ration { None = 0, Half = 1, Full = 2, Double = 3 } default Full);
u8_enum!(Tax { None = 0, Light = 1, Fair = 2, Heavy = 3 } default Light);

pub const MOOD_START: i32 = 50;
/// Newcomers walk in at this mood or better, and people leave below the other.
pub const WELCOMING: i32 = 50;
pub const LEAVING: i32 = 25;
/// Seconds between two departures.
pub const DEPARTURE_SECS: u64 = 12;
/// How many go at once: a crowd empties no slower than a hamlet.
pub fn leavers(heads: i32) -> i32 {
    1 + heads / 25
}

/// Seconds without bread are counted no further than this.
pub const FAMINE_MOST: i32 = 480;
/// Seconds of famine after which the soldiers' bread is gone as well, and after
/// which they begin to slip away.
pub const GARRISON_HUNGERS: i32 = 60;
pub const DESERT_AFTER: i32 = 120;
pub const DESERT_SECS: u64 = 16;
/// Mood lost for so long a famine, over what empty bowls cost by themselves. No
/// well and no shrine makes up for it.
pub fn gloom(famine: i32) -> i32 {
    famine.min(FAMINE_MOST) / 6
}
/// Gloom a town comes to when it goes on eating, or not eating, as it does now.
pub fn gloom_ahead(ate: bool) -> i32 {
    gloom(famine(0, FAMINE_MOST, ate))
}
/// Famine after `secs` more seconds in which the town did or did not eat. One
/// good loaf does not make up for a lean month.
pub fn famine(was: i32, secs: i32, ate: bool) -> i32 {
    (was + if ate { -2 * secs } else { secs }).clamp(0, FAMINE_MOST)
}
/// Walking cost, in tiles, within which a house is served.
pub const SERVICE_REACH: i32 = 9;
/// A road tile counts for this much of a tile when service is measured, so a
/// street carries it 15 tiles.
pub const SERVICE_ROAD: Fx = crate::fx!("0.6");

/// What a home wants in reach.
pub const SERVICES: [BuildingKind; 4] =
    [BuildingKind::Well, BuildingKind::Bakery, BuildingKind::Shrine, BuildingKind::Market];
/// Mood lost when every home lies in smoke.
const SMOKE: i32 = 15;
/// Mood while a feast lasts, how long that is, and its price for each head.
pub const FEAST: i32 = 10;
pub const FEAST_SECS: u64 = 120;
pub const FEAST_FOOD: i32 = 3;
pub const FEAST_GOLD: i32 = 1;
pub fn feast_price(heads: i32) -> Goods {
    Goods::of(&[(Good::Food, heads * FEAST_FOOD), (Good::Gold, heads * FEAST_GOLD)])
}
/// Mood for each finished stage of a great work.
pub const PRIDE: i32 = 4;

u8_enum!(
    /// What a town may find on its table.
    Dish { Bread = 0, Fish = 1, Game = 2, Fruit = 3 } default Bread
);
pub const DISHES: usize = Dish::ALL.len();
/// Mood for every dish besides the first, and seconds one is remembered after
/// the last of it came in.
pub const VARIETY: i32 = 4;
pub const DISH_SECS: u64 = 240;

/// Homes, how many of them each of `SERVICES` reaches, and how many lie in
/// smoke.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Comfort {
    pub homes: i32,
    pub served: [i32; SERVICES.len()],
    pub smoked: i32,
    /// Different dishes on the table of late.
    pub dishes: i32,
}

impl Comfort {
    /// Mood the town settles at under a policy, before events.
    pub fn mood(&self, ration: Ration, tax: Tax) -> i32 {
        let part = |n: i32| Fx::from_num(n) / Fx::from_num(self.homes.max(1));
        let table = if ration == Ration::None { 0 } else { (self.dishes - 1).max(0) * VARIETY };
        (mood_target(ration, tax, self.served.map(part), part(self.smoked)) + table).min(100)
    }
}

/// Hundredths a townsman's work gains by the mood about him: two thirds
/// of one for each point over fifty.
pub fn pace_pct(mood: i32) -> i32 {
    ((mood - MOOD_START) * 2 / 3).clamp(-15, 30)
}

/// Mood the town settles at under a policy, before events. `served` is the share
/// of homes each of `SERVICES` reaches, `smoke` the share lying in smoke.
pub fn mood_target(ration: Ration, tax: Tax, served: [Fx; 4], smoke: Fx) -> i32 {
    let bread = [-30, -10, 0, 15][ration as usize];
    let coin = [10, 0, -10, -25][tax as usize];
    let care: i32 = served
        .iter()
        .map(|s| (*s * 10).round().to_num::<i32>().clamp(0, 10))
        .sum();
    let foul = (smoke * i64::from(SMOKE)).round().to_num::<i32>();
    (MOOD_START + bread + coin + care - foul).clamp(0, 100)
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
    (12 - (mood - WELCOMING) / 7).clamp(6, 12) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_keeps_a_new_town_growing() {
        assert!(mood_target(Ration::default(), Tax::default(), [Fx::ZERO; 4], Fx::ZERO) >= WELCOMING);
        assert!(mood_target(Ration::Half, Tax::Heavy, [Fx::ZERO; 4], Fx::ZERO) < LEAVING);
        assert!(mood_target(Ration::Half, Tax::Heavy, [Fx::ONE; 4], Fx::ZERO) > LEAVING);
    }

    #[test]
    fn a_varied_table_pleases_whoever_is_fed() {
        let mood = |dishes, ration| Comfort { homes: 1, dishes, ..Comfort::default() }.mood(ration, Tax::Light);
        assert_eq!(mood(0, Ration::Full), mood(1, Ration::Full));
        assert_eq!(mood(4, Ration::Full) - mood(1, Ration::Full), 3 * VARIETY);
        assert_eq!(mood(4, Ration::None), mood(0, Ration::None));
    }

    #[test]
    fn no_comfort_outlasts_a_famine() {
        let best = Comfort { homes: 1, served: [1; 4], smoked: 0, dishes: 4 }.mood(Ration::None, Tax::None);
        assert!(best >= LEAVING, "one empty day must not drive them out");
        assert!(best - gloom(FAMINE_MOST) < LEAVING);
        // Hunger still deepens, so the end of it is told and not the middle.
        assert_eq!((gloom_ahead(false), gloom_ahead(true)), (gloom(FAMINE_MOST), 0));
        let mut f = 0;
        for _ in 0..100 {
            f = famine(f, 2, false);
        }
        assert_eq!((f, famine(f, 2, true), famine(1, 2, true)), (200, 196, 0));
    }

    #[test]
    fn small_flows_add_up_to_exactly_what_is_owed() {
        for total in [0, 1, 7, 29, 30, 31, 400] {
            assert_eq!((0..30).map(|n| due(total, n + 60, 30)).sum::<i32>(), total);
        }
    }
}
