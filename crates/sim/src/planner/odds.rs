//! Who wins a fight, and what is left of him. Numbers count by their square, as
//! in any fight where everybody can reach somebody, tempered because lines meet
//! on a front and companies run long before they are dead.

use crate::combat::DAMAGE_MATRIX;
use crate::companies::{CompanyKind, Role, company_def};
use crate::math::{Fx, fx_sqrt};

/// A company as it is weighed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub kind: CompanyKind,
    pub men: Fx,
    /// How ready it is, from zero to one: nerve, thirst and hunger together.
    pub heart: Fx,
}

impl Band {
    pub fn whole(kind: CompanyKind, men: i32) -> Band {
        Band { kind, men: Fx::from_num(men), heart: Fx::ONE }
    }
}

/// What a man of each kind proved to be worth in thousands of fights beyond what
/// his numbers say, against a sergeant. `scripts/odds.py` finds these.
fn proven(kind: CompanyKind) -> Fx {
    match kind {
        CompanyKind::Levy => crate::fx!("1.74"),
        CompanyKind::Sergeants => Fx::ONE,
        CompanyKind::Crossbows => crate::fx!("2.03"),
        CompanyKind::Knights => crate::fx!("1.62"),
        CompanyKind::Turcopoles => crate::fx!("1.92"),
        CompanyKind::SpearGuard => crate::fx!("1.15"),
        CompanyKind::Archers => crate::fx!("3.07"),
        CompanyKind::Turkmens => crate::fx!("1.69"),
        CompanyKind::Mamluks => crate::fx!("1.82"),
        _ => crate::fx!("1.7"),
    }
}

/// Weight of one man of `kind` against the average of `foes`.
fn man(kind: CompanyKind, foes: &[Band], friends: &[Band]) -> Fx {
    let def = company_def(kind);
    if def.attack == 0 {
        return Fx::ZERO;
    }
    let total: Fx = foes.iter().map(|f| f.men).sum();
    let mean = |of: &dyn Fn(&Band) -> Fx| {
        if total <= Fx::ZERO { of(&Band::whole(CompanyKind::Levy, 1)) } else { foes.iter().map(|f| of(f) * f.men).sum::<Fx>() / total }
    };
    let share = |bands: &[Band], role: Role| {
        let all: Fx = bands.iter().map(|b| b.men).sum();
        let some: Fx = bands.iter().filter(|b| company_def(b.kind).role == role).map(|b| b.men).sum();
        if all > Fx::ZERO { some / all } else { Fx::ZERO }
    };
    let bite = mean(&|f| DAMAGE_MATRIX[def.damage as usize][company_def(f.kind).armor as usize]);
    let guard = mean(&|f| DAMAGE_MATRIX[company_def(f.kind).damage as usize][def.armor as usize]);
    let hurt = Fx::from_num(def.attack) * bite / i64::from(def.strike_ticks);
    let mut worth = fx_sqrt(Fx::from_num(def.hp) * hurt / guard.max(crate::fx!("0.1")));
    let (horse, shot) = (share(foes, Role::Horse), share(foes, Role::Missile));
    match def.role {
        Role::Missile => {
            // Behind a line they shoot unharmed; alone they are ridden down.
            let line = share(friends, Role::Foot) + share(friends, Role::Horse) / 2;
            worth *= crate::fx!("0.8") + line.min(crate::fx!("0.5")) - horse * crate::fx!("0.3") * (Fx::ONE - line);
        }
        Role::Horse => {
            worth *= Fx::ONE + (def.charge - Fx::ONE).min(Fx::from_num(3)) / 10 + shot * crate::fx!("0.25");
            let set: Fx = foes.iter().filter(|f| company_def(f.kind).braces).map(|f| f.men).sum();
            if total > Fx::ZERO {
                worth *= Fx::ONE - set / total * crate::fx!("0.25");
            }
        }
        Role::Foot if def.braces => worth *= Fx::ONE + horse * crate::fx!("0.3"),
        Role::Engine => worth /= 4,
        _ => {}
    }
    worth * proven(kind)
}

/// Fighting power of one side against the other.
pub fn power(ours: &[Band], theirs: &[Band]) -> Fx {
    ours.iter()
        .map(|b| b.men * man(b.kind, theirs, ours) * (crate::fx!("0.4") + b.heart * crate::fx!("0.6")))
        .sum()
}

/// Chance the first of two powers beats the second.
pub fn chance(ours: Fx, theirs: Fx) -> Fx {
    if ours <= Fx::ZERO {
        return Fx::ZERO;
    }
    if theirs <= Fx::ZERO {
        return Fx::ONE;
    }
    // A quotient by next to nothing does not fit the number.
    let r = match () {
        () if ours >= theirs * 10 => Fx::from_num(10),
        () if theirs >= ours * 10 => crate::fx!("0.1"),
        () => ours / theirs,
    };
    let cube = r * r * r;
    cube * cube / (Fx::ONE + cube * cube)
}

/// Chance of beating them on open ground.
pub fn odds(ours: &[Band], theirs: &[Band]) -> Fx {
    chance(power(ours, theirs), power(theirs, ours))
}

/// Shares of each side left when one has run: winner's losses fall with the
/// square of his advantage, and the loser gets away with the part that ran first.
pub fn aftermath(ours: Fx, theirs: Fx) -> (Fx, Fx) {
    if ours <= Fx::ZERO {
        return (Fx::ZERO, Fx::ONE);
    }
    if theirs <= Fx::ZERO {
        return (Fx::ONE, Fx::ZERO);
    }
    let (won, r) = if ours >= theirs { (true, theirs / ours) } else { (false, ours / theirs) };
    let winner = Fx::ONE - r * r * crate::fx!("0.42");
    let loser = crate::fx!("0.45") * r;
    if won { (winner, loser) } else { (loser, winner) }
}

/// Strength in whole-company points as a share that can be compared across kinds.
pub fn points(bands: &[Band]) -> Fx {
    bands.iter().map(|b| b.men * company_def(b.kind).weight / Fx::from_num(company_def(b.kind).men)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use CompanyKind::*;

    fn b(kind: CompanyKind) -> Band {
        Band::whole(kind, i32::from(company_def(kind).men))
    }

    #[test]
    fn equal_forces_have_an_even_chance_and_numbers_tell() {
        let one = [b(Sergeants)];
        assert!((odds(&one, &one) - crate::fx!("0.5")).abs() < crate::fx!("0.01"));
        let two = [b(Sergeants), b(Sergeants)];
        assert!(odds(&two, &one) > crate::fx!("0.85") && odds(&one, &two) < crate::fx!("0.15"));
        let tired = [Band { heart: crate::fx!("0.3"), ..b(Sergeants) }];
        assert!(odds(&tired, &one) < crate::fx!("0.35"));
    }

    #[test]
    fn a_mixed_line_beats_the_same_points_of_bows_alone() {
        let mixed = [b(SpearGuard), b(Archers)];
        let bows = [b(Archers), b(Archers)];
        let horse = [b(Knights), b(Turcopoles)];
        assert!(odds(&mixed, &horse) > odds(&bows, &horse));
    }

    #[test]
    fn next_to_nobody_is_as_good_as_nobody() {
        assert!(chance(Fx::from_num(90), Fx::DELTA) > crate::fx!("0.99"));
        assert!(chance(Fx::DELTA, Fx::from_num(90)) < crate::fx!("0.01"));
    }

    #[test]
    fn the_stronger_side_keeps_more_the_stronger_it_is() {
        let (a, x) = aftermath(Fx::from_num(3), Fx::ONE);
        let (c, y) = aftermath(crate::fx!("1.2"), Fx::ONE);
        assert!(a > c && x < y && a > crate::fx!("0.9"));
        assert_eq!(aftermath(Fx::ONE, Fx::from_num(3)).1, a);
    }
}
