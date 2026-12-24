use crate::enums::u8_enum;
use crate::math::Fx;

u8_enum!(Ration { None = 0, Half = 1, Full = 2, Double = 3 } default Full);
u8_enum!(Tax { None = 0, Light = 1, Fair = 2, Heavy = 3 } default Light);

pub const MOOD_START: i32 = 50;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_keeps_a_new_town_growing() {
        assert!(mood_target(Ration::default(), Tax::default(), [Fx::ZERO; 3]) >= MOOD_START);
        assert!(mood_target(Ration::Half, Tax::Heavy, [Fx::ZERO; 3]) < 25);
        assert!(mood_target(Ration::Half, Tax::Heavy, [Fx::ONE; 3]) > 25);
    }
}
