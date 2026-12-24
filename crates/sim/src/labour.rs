use crate::enums::u8_enum;

u8_enum!(Calling { Farming = 0, Wood = 1, Rock = 2, Craft = 3, Building = 4 } default Farming);

pub const CALLINGS: usize = Calling::ALL.len();
/// Shares of the labour board before anybody touches it.
pub const LABOUR_START: [u8; CALLINGS] = [4, 3, 1, 1, 2];

/// How many of `people` each calling should have, by largest remainder. Ties go
/// to the earlier calling, so every peer agrees.
pub fn quotas(shares: [u8; CALLINGS], people: i32) -> [i32; CALLINGS] {
    let total: i32 = shares.iter().map(|&s| i32::from(s)).sum();
    if total == 0 || people <= 0 {
        return [0; CALLINGS];
    }
    let mut out = shares.map(|s| i32::from(s) * people / total);
    let mut order: Vec<usize> = (0..CALLINGS).collect();
    order.sort_by_key(|&i| (-(i32::from(shares[i]) * people % total), i));
    let short = people - out.iter().sum::<i32>();
    for &i in order.iter().take(short as usize) {
        out[i] += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotas_place_everyone_and_respect_a_zero() {
        for people in 0..60 {
            assert_eq!(quotas(LABOUR_START, people).iter().sum::<i32>(), people);
            assert_eq!(quotas([1, 0, 1, 0, 3], people)[1], 0);
        }
        assert_eq!(quotas([0; CALLINGS], 9), [0; CALLINGS]);
    }
}
