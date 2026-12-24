use crate::math::Fx;

pub const NERVE_MAX: Fx = crate::fx!("100");
/// Below this a company runs; above the other it takes orders again.
pub const NERVE_BREAK: Fx = crate::fx!("20");
pub const NERVE_RALLY: Fx = crate::fx!("50");

/// Nerve a company of `size` loses with each man.
pub fn loss_per_man(size: i32, resolve: Fx) -> Fx {
    Fx::from_num(160) / Fx::from_num(size.max(1)) / resolve.max(crate::fx!("0.1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frontal_fight_breaks_a_company_at_half_its_men() {
        let mut nerve = NERVE_MAX;
        let mut dead = 0;
        while nerve > NERVE_BREAK {
            nerve -= loss_per_man(12, Fx::ONE);
            dead += 1;
        }
        assert!((6..=7).contains(&dead), "broke at {dead} of 12");
    }
}
