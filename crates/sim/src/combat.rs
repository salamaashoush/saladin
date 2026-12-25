use crate::enums::{ArmorClass, DamageType};
use crate::math::Fx;

/// Attack multiplier per (damage type, armour class). Slash glances off mail,
/// blunt ignores it, and only siege weapons crack stone.
pub const DAMAGE_MATRIX: [[Fx; 4]; 5] = [
    // Unarmored          Leather            Mail               Stone
    [crate::fx!("1.25"), crate::fx!("1.0"), crate::fx!("0.6"), crate::fx!("0.25")], // Slash
    [crate::fx!("1.15"), crate::fx!("1.0"), crate::fx!("0.55"), crate::fx!("0.2")], // Pierce
    [crate::fx!("0.9"), crate::fx!("1.0"), crate::fx!("1.25"), crate::fx!("0.5")],  // Blunt
    [crate::fx!("0.4"), crate::fx!("0.5"), crate::fx!("0.75"), crate::fx!("2.5")],   // Siege
    [crate::fx!("1.0"), crate::fx!("1.05"), crate::fx!("1.3"), crate::fx!("0.2")], // Bolt
];

/// Damage of one blow, floored to whole hit points and never below 1.
pub fn blow(attack: i32, kind: DamageType, armor: ArmorClass, multiplier: Fx) -> i32 {
    let raw = Fx::from_num(attack) * DAMAGE_MATRIX[kind as usize][armor as usize] * multiplier;
    raw.floor().to_num::<i32>().max(1)
}

/// What a blow gains or loses by falling downhill, per tile of drop, and at most.
const SLOPE_EDGE: Fx = crate::fx!("0.12");
const SLOPE_MOST: Fx = crate::fx!("0.24");

/// Advantage of standing `drop` tiles above the man one strikes at.
pub fn height_edge(drop: Fx) -> Fx {
    Fx::ONE + (drop * SLOPE_EDGE).clamp(-SLOPE_MOST, SLOPE_MOST)
}

/// Tiles of range a missile gains from a drop, never more than two.
pub fn height_reach(drop: Fx) -> Fx {
    (drop / 2).clamp(-Fx::ONE, Fx::from_num(2))
}

/// A rider must cover this much ground before his charge means anything.
pub const RUN_UP: Fx = crate::fx!("3");
/// Ticks a man lies whom a charging horse has struck, and how far it throws him.
pub const THROWN: u8 = 30;
pub const THROWN_BACK: Fx = crate::formation::places(4, 3);
/// What a rider keeps of his run past the man he has ridden down.
pub const RIDES_ON: Fx = crate::fx!("2");
/// Foot that charge in a wedge hit this much harder.
pub const WEDGE_BLOW: Fx = crate::fx!("3");
/// What a set spear does to the horse that rides onto it.
pub const SPEAR_BLOW: Fx = crate::fx!("14");
/// Spears held against horse that has lost its speed, from the front, and the
/// closed shields of men with swords.
pub const SPEARS_KEEP_OFF: Fx = crate::fx!("1.5");
pub const SHIELDS_KEEP_OFF: Fx = crate::fx!("1.25");
/// Blows in a hundred that get through to a man who sees them coming and has
/// something better than a knife to turn them with: two even lines stand for half
/// a minute. From behind, from the side and at the charge every blow lands.
pub const GETS_THROUGH: i32 = 19;
/// The same for a bowman, who has only the knife.
pub const PAST_A_KNIFE: i32 = 40;
/// Shields up: missiles and blows from the front.
pub const SHIELDED: Fx = crate::fx!("0.6");
pub const WARDED: Fx = crate::fx!("0.7");
/// A bowman with a knife, and one on horseback with a sabre.
pub const KNIFE: i32 = 6;
pub const SABRE: i32 = 8;
/// The same sabre when horse goes in among bowmen to stay.
pub const RIDES_DOWN: i32 = 15;
/// A flat bolt lobbed over the heads of friends.
pub const LOBBED: Fx = crate::fx!("0.6");
/// Loosed from the saddle at speed.
pub const FROM_THE_SADDLE: Fx = crate::fx!("0.7");

/// Light horse never bunch up and never keep still: fewer shots find them.
pub const SCATTERED: i32 = 30;

/// Shots in a hundred that strike. Distance and a moving mark spoil the aim.
pub fn aim(gap: Fx, range: Fx, moving: bool) -> i32 {
    let far = (gap / range.max(Fx::ONE)).min(Fx::ONE) * 35;
    95 - far.to_num::<i32>() - if moving { 15 } else { 0 }
}

/// How well one blow lands, from a number in 0..100: never the same twice.
pub fn luck_of(roll: i32) -> Fx {
    crate::fx!("0.7") + Fx::from_num(roll) * crate::fx!("0.006")
}

/// Shots in a hundred that find a friend when the mark stands in a melee.
pub fn stray(friends: i32, foes: i32) -> i32 {
    if friends <= 0 { 0 } else { 25 * friends / (friends + foes.max(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_siege_weapons_crack_stone() {
        let hit = |d| blow(20, d, ArmorClass::Stone, Fx::ONE);
        for soft in [DamageType::Slash, DamageType::Pierce, DamageType::Blunt] {
            assert!(hit(DamageType::Siege) >= 4 * hit(soft));
        }
        assert_eq!(blow(1, DamageType::Pierce, ArmorClass::Stone, Fx::ONE), 1);
    }

    #[test]
    fn the_man_uphill_has_the_better_of_it() {
        assert!(height_edge(Fx::ONE) > Fx::ONE && height_edge(-Fx::ONE) < Fx::ONE);
        assert_eq!(height_edge(Fx::from_num(50)), height_edge(Fx::from_num(3)));
        assert!(height_reach(Fx::from_num(3)) > Fx::ONE);
    }

    #[test]
    fn a_far_and_moving_mark_is_harder_to_hit() {
        let range = Fx::from_num(8);
        assert!(aim(Fx::ONE, range, false) > aim(range, range, false));
        assert!(aim(range, range, true) >= 40);
        assert_eq!(stray(0, 3), 0);
        assert!(stray(1, 3) < stray(3, 1));
    }
}
