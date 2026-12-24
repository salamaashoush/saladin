use crate::companies::{CompanyKind, Trait};
use crate::enums::Faction;
use crate::math::Fx;
use crate::water::parched;

/// Within this of one of his own stores a man draws nothing at all.
pub const SUPPLY_RADIUS: Fx = crate::fx!("34");
/// Carts of the military orders reach further.
pub const SUPPLY_RADIUS_CRUSADER: Fx = crate::fx!("40");
/// A held well keeps men this far round it, and drains nobody's larder there.
pub const WELL_RADIUS: Fx = crate::fx!("20");
/// Tiles beyond the radius that cost one further full ration.
pub const SUPPLY_SPAN: Fx = crate::fx!("34");
pub const MAX_STRAIN: Fx = crate::fx!("3");
/// Food a man draws per economy tick per unit of strain. Sim, bot and interface
/// all price the road through this one number.
pub const FIELD_RATION: Fx = crate::fx!("0.04");
/// Under this share of a ration men go hungry.
pub const HUNGRY: Fx = crate::fx!("0.6");

pub fn radius(side: Faction) -> Fx {
    match side {
        Faction::Crusader => SUPPLY_RADIUS_CRUSADER,
        Faction::Ayyubid => SUPPLY_RADIUS,
    }
}

/// How hard the road pulls on a company `dist` from something that feeds it as
/// far as `radius`.
pub fn strain(dist: Fx, radius: Fx) -> Fx {
    ((dist - radius) / SUPPLY_SPAN).clamp(Fx::ZERO, MAX_STRAIN)
}

pub fn bill(men: i32, strain: Fx) -> Fx {
    FIELD_RATION * strain.max(Fx::ZERO) * Fx::from_num(men.max(0))
}

/// A company's own bill, with everything that makes it lighter or heavier.
pub fn company_bill(
    kind: CompanyKind,
    men: i32,
    strain: Fx,
    thirst: Fx,
    side: Faction,
    trait_: Option<Trait>,
    clans: bool,
) -> Fx {
    if clans && kind == CompanyKind::Turkmens {
        return Fx::ZERO;
    }
    let mut out = bill(men, strain);
    if side == Faction::Ayyubid {
        out = out * 3 / 4;
    }
    if trait_ == Some(Trait::Frugal) {
        out = out * 3 / 4;
    }
    if parched(thirst) { out * 2 } else { out }
}

/// Everyone in the field gets the same share when the larder runs short.
pub fn ration(food: Fx, bill: Fx) -> Fx {
    if bill <= Fx::ZERO || food >= bill { Fx::ONE } else { food.max(Fx::ZERO) / bill }
}

/// Whole food due this economy tick on a bill with a fraction, so that the
/// fractions are paid in time without a debt having to be kept.
pub fn due(bill: Fx, turn: u64) -> i32 {
    let turn = Fx::from_num(turn % 1024);
    ((bill * (turn + Fx::ONE)).floor() - (bill * turn).floor()).to_num()
}

/// The most nerve dry or hungry men can have.
pub fn nerve_ceiling(thirst: Fx, fed: Fx) -> Fx {
    match (parched(thirst), fed < HUNGRY) {
        (true, true) => crate::fx!("40"),
        (false, false) => crate::nerve::NERVE_MAX,
        _ => crate::fx!("60"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_garrison_at_home_costs_nothing_and_depth_costs_more() {
        let at = |d| strain(d, SUPPLY_RADIUS);
        assert_eq!(bill(200, at(SUPPLY_RADIUS)), Fx::ZERO);
        let near = bill(20, at(crate::fx!("50")));
        let far = bill(20, at(crate::fx!("90")));
        assert!(near > Fx::ZERO && far > near);
        assert_eq!(at(crate::fx!("900")), MAX_STRAIN);
        assert!(strain(crate::fx!("60"), radius(Faction::Crusader)) < at(crate::fx!("60")));
    }

    #[test]
    fn a_shortfall_is_shared() {
        assert_eq!(ration(crate::fx!("5"), crate::fx!("10")), crate::fx!("0.5"));
        assert_eq!(ration(crate::fx!("-1"), crate::fx!("10")), Fx::ZERO);
    }

    #[test]
    fn small_bills_are_paid_in_full_over_time() {
        for b in ["0.3", "0.04", "7.77"] {
            let b = Fx::from_str(b).unwrap();
            let paid: i32 = (0..1000).map(|t| due(b, t)).sum();
            assert!((Fx::from_num(paid) - b * 1000).abs() <= Fx::ONE, "{b} paid {paid}");
        }
    }

    #[test]
    fn clans_and_frugal_companies_live_lighter_and_the_dry_eat_double() {
        let ask = |kind, thirst, side, t, clans| company_bill(kind, 10, Fx::ONE, thirst, side, t, clans);
        let plain = ask(CompanyKind::Sergeants, Fx::ZERO, Faction::Crusader, None, false);
        assert!(ask(CompanyKind::Archers, Fx::ZERO, Faction::Ayyubid, None, false) < plain);
        assert!(ask(CompanyKind::Sergeants, Fx::ZERO, Faction::Crusader, Some(Trait::Frugal), false) < plain);
        assert_eq!(ask(CompanyKind::Sergeants, crate::water::THIRST_MAX, Faction::Crusader, None, false), plain * 2);
        assert_eq!(ask(CompanyKind::Turkmens, Fx::ZERO, Faction::Ayyubid, None, true), Fx::ZERO);
    }

    #[test]
    fn dry_and_hungry_men_break_after_fewer_losses() {
        let deaths = |mut nerve: Fx| {
            let mut n = 0;
            while nerve > crate::nerve::NERVE_BREAK {
                nerve -= crate::nerve::loss_per_man(12, Fx::ONE);
                n += 1;
            }
            n
        };
        let rested = deaths(nerve_ceiling(Fx::ZERO, Fx::ONE));
        let dry = deaths(nerve_ceiling(crate::water::THIRST_MAX, Fx::ONE));
        let both = deaths(nerve_ceiling(crate::water::THIRST_MAX, Fx::ZERO));
        assert!(rested * 2 >= dry * 3 && dry > both, "{rested} {dry} {both}");
    }
}
