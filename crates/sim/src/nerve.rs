use crate::math::Fx;

pub const NERVE_MAX: Fx = crate::fx!("100");
/// Near this a company runs; above the other it takes orders again.
pub const NERVE_BREAK: Fx = crate::fx!("20");
pub const NERVE_RALLY: Fx = crate::fx!("50");

/// Nobody knows beforehand when a company will run, not even the company. From a
/// number in 0..=20, the nerve at which it does.
pub fn breaks_at(roll: u32) -> Fx {
    NERVE_BREAK + Fx::from_num(roll.min(20)) - Fx::from_num(10)
}

/// Nerve a company of `size` loses with each man.
pub fn loss_per_man(size: i32, resolve: Fx) -> Fx {
    Fx::from_num(190) / Fx::from_num(size.max(1)) / resolve.max(crate::fx!("0.1"))
}

/// Shocks, before resolve divides them.
pub const FLANKED: Fx = crate::fx!("15");
pub const TAKEN_IN_REAR: Fx = crate::fx!("25");
pub const RIDDEN_DOWN: Fx = crate::fx!("20");
pub const FRIENDS_RUN: Fx = crate::fx!("12");
pub const LEADER_LOST: Fx = crate::fx!("20");
/// Ticks before the same company can be flanked, or ridden down, again.
pub const SHOCK_REST: u64 = 200;
/// Friends running shake a company twice in this many ticks and no more.
pub const DREAD_REST: u64 = 100;
/// How far a broken company, a fallen leader and a standing leader are felt.
pub const DREAD_REACH: Fx = crate::fx!("14");
pub const LOSS_REACH: Fx = crate::fx!("25");
pub const LEADER_REACH: Fx = crate::fx!("14");
/// Enemies nearer than this keep the broken running.
pub const SAFE_FROM: Fx = crate::fx!("14");
/// Ticks without a blow before nerve mends.
pub const BREATHER: u64 = 100;
/// Two breaks within this many ticks shatter a company.
pub const SHATTER_WITHIN: u64 = 3600;
/// Mended per second out of contact.
pub const MENDS: Fx = crate::fx!("2");

/// The most nerve thirst and hunger leave.
pub fn ceiling(thirst: Fx, fed: Fx) -> Fx {
    let parched = thirst >= Fx::from_num(100);
    let hungry = fed <= crate::fx!("0.5");
    match (parched, hungry) {
        (true, true) => crate::fx!("40"),
        (false, false) => NERVE_MAX,
        _ => crate::fx!("60"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_fight_breaks_a_company_before_half_its_men_are_down() {
        let mut nerve = NERVE_MAX;
        let mut dead = 0;
        while nerve > NERVE_BREAK {
            nerve -= loss_per_man(12, Fx::ONE);
            dead += 1;
        }
        assert!((4..=6).contains(&dead), "broke at {dead} of 12");
    }
}
