use crate::math::Fx;

/// Within this of one of his own stores a man draws nothing at all.
pub const SUPPLY_RADIUS: Fx = crate::fx!("34");
/// Tiles beyond the radius that cost one further full ration.
pub const SUPPLY_SPAN: Fx = crate::fx!("34");
pub const MAX_STRAIN: Fx = crate::fx!("3");
/// Food a man draws per economy tick per unit of strain. Sim, bot and interface
/// all price the road through this one number.
pub const FIELD_RATION: Fx = crate::fx!("0.1");

/// How hard the road pulls on a company this far from its nearest store.
pub fn strain(dist_to_store: Fx) -> Fx {
    ((dist_to_store - SUPPLY_RADIUS) / SUPPLY_SPAN).clamp(Fx::ZERO, MAX_STRAIN)
}

pub fn bill(men: i32, strain: Fx) -> Fx {
    FIELD_RATION * strain.max(Fx::ZERO) * Fx::from_num(men.max(0))
}

/// Everyone in the field gets the same share when the larder runs short.
pub fn ration(food: Fx, bill: Fx) -> Fx {
    if bill <= Fx::ZERO || food >= bill { Fx::ONE } else { food.max(Fx::ZERO) / bill }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_garrison_at_home_costs_nothing_and_depth_costs_more() {
        assert_eq!(bill(200, strain(SUPPLY_RADIUS)), Fx::ZERO);
        let near = bill(20, strain(crate::fx!("50")));
        let far = bill(20, strain(crate::fx!("90")));
        assert!(near > Fx::ZERO && far > near);
        assert_eq!(strain(crate::fx!("900")), MAX_STRAIN);
    }

    #[test]
    fn a_shortfall_is_shared() {
        assert_eq!(ration(crate::fx!("5"), crate::fx!("10")), crate::fx!("0.5"));
        assert_eq!(ration(crate::fx!("-1"), crate::fx!("10")), Fx::ZERO);
    }
}
